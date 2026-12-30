//! Rust host. `play` discovers a live sim after simd is running.

use std::env;
use std::io::{self, Read, Write};
use std::process::ExitCode;
use std::sync::atomic::{AtomicI32, Ordering};
use std::thread;
use std::time::Duration;

use cargopit::acr;
use cargopit::cli::{self, ProgramAction};
use cargopit::control::{self, ControlEffect, SessionStatus};
use cargopit::devices::{self, InitNotice, LoadedDevices};
use cargopit::games::{self, PlayAction, PlayPhase, SeenSim};
use cargopit::log::{self, Level};
use cargopit::scheduler::{self, TimerKind};
use cargopit::shaker_trace;
use cargopit::simd::{self, EnsureStart, EnsureStatus};
use cargopit::stdin_quit;
use cargopit::tach;
use cargopit::testmode;
use cargopit::tyres::{self, TyreSimFlags};
use cargopit::udp;
use cargopit_devices::clock::{Clock, SystemClock};
use cargopit_devices::telemetry::Telemetry;
use cargopit_devices::transport::{PulseOutcome, PulseSession, ShakerEvent};
use simapi_sys::GameSession;

const STOP_SIGNAL_NONE: i32 = 0;
const SIM_CLEAR_NOT_SIMD: bool = false;
static STOP_SIGNAL: AtomicI32 = AtomicI32::new(STOP_SIGNAL_NONE);

/// # Safety
/// Installed as a POSIX signal handler. It only stores the signal number.
unsafe extern "C" fn on_stop_signal(signum: i32) {
    STOP_SIGNAL.store(signum, Ordering::Relaxed);
}

fn install_stop_signals() {
    unsafe {
        libc::signal(
            libc::SIGINT,
            on_stop_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGTERM,
            on_stop_signal as *const () as libc::sighandler_t,
        );
    }
}

use std::net::UdpSocket;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let parsed = cli::parse(&args);
    if let Some(line) = &parsed.version_line {
        println!("{line}");
        return ExitCode::SUCCESS;
    }
    if parsed.usage || parsed.action == ProgramAction::Exit {
        print!("{}", cli::usage_text());
        return ExitCode::SUCCESS;
    }
    match parsed.action {
        ProgramAction::Play => play(&parsed),
        ProgramAction::Test => test_mode(&parsed),
        ProgramAction::ConfigTach => config_tach(&parsed),
        ProgramAction::HapticsReplay => haptics_replay(&parsed),
        ProgramAction::HapticsCalibration => haptics_calibration(&parsed),
        ProgramAction::HapticsProfile => haptics_profile(&parsed),
        ProgramAction::HapticsImportInspect => haptics_import_inspect(&parsed),
        ProgramAction::HapticsMigrateCheck => haptics_migrate_check(&parsed),
        ProgramAction::HapticsMigrateUnsupported => {
            eprintln!("haptics migrate: only --check preflight is available; apply and rollback are not implemented");
            ExitCode::FAILURE
        }
        ProgramAction::Exit => ExitCode::SUCCESS,
    }
}

fn haptics_migrate_check(parsed: &cli::Invocation) -> ExitCode {
    let path = parsed
        .migration_config
        .as_ref()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(cargopit_config::paths::default_config_path);
    let result = (|| -> Result<_, Box<dyn std::error::Error>> {
        let contents = std::fs::read_to_string(&path)?;
        let config = cargopit_config::config::parse_cargopit(&contents)?;
        Ok(cargopit::migration_check::inspect(&config))
    })();
    match result {
        Ok(report) => {
            let blocked = report.profiles.iter().any(|profile| {
                profile.status == cargopit::migration_check::PreflightStatus::Blocked
            });
            let output = serde_json::json!({"stage":"preflight_only", "profiles":report.profiles});
            println!(
                "{}",
                serde_json::to_string_pretty(&output).expect("serializable preflight")
            );
            if blocked {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(error) => {
            eprintln!("haptics migrate --check: {error}");
            ExitCode::FAILURE
        }
    }
}

fn haptics_import_inspect(parsed: &cli::Invocation) -> ExitCode {
    let result = parsed
        .import_inspect
        .as_ref()
        .ok_or_else(|| "missing import inspection arguments".into())
        .and_then(run_import_inspect);
    match result {
        Ok(()) => {
            println!("inspection report written; routes and formulas remain disabled");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("haptics import inspect: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_import_inspect(args: &cli::ImportInspect) -> Result<(), Box<dyn std::error::Error>> {
    let input = std::fs::File::open(&args.input)?;
    let original = serde_json::from_reader(input)?;
    let mappings: std::collections::BTreeMap<String, String> = args
        .mapping
        .as_ref()
        .map(|path| -> Result<_, Box<dyn std::error::Error>> {
            Ok(serde_json::from_reader(std::fs::File::open(path)?)?)
        })
        .transpose()?
        .unwrap_or_default();
    let inherited_gain = args.global_gain.as_deref().map(str::parse).transpose()?;
    let report = cargopit_haptics::shaker_import::inspect_profile_with_inherited_gain(
        original,
        &mappings,
        inherited_gain,
    )?;
    let data = serde_json::to_vec_pretty(&report)?;
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&args.output)?;
    output.write_all(&data)?;
    Ok(())
}

fn haptics_profile(parsed: &cli::Invocation) -> ExitCode {
    let result = parsed
        .profile
        .as_ref()
        .ok_or_else(|| "missing profile action".into())
        .and_then(run_profile);
    match result {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("haptics profile: {error}");
            ExitCode::FAILURE
        }
    }
}

// The sidecar stays in place so every writer locks the same inode, even while
// the book itself is atomically replaced. Closing the file releases the lock.
fn lock_profile_book(path: &std::path::Path) -> io::Result<std::fs::File> {
    use std::os::fd::AsRawFd;

    const PROFILE_LOCK_SUFFIX: &str = ".lock";
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    let mut name = path.as_os_str().to_os_string();
    name.push(PROFILE_LOCK_SUFFIX);
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(name)?;
    loop {
        // SAFETY: the live file owns this descriptor until the lock is released.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 {
            return Ok(file);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

fn run_profile(command: &cli::ProfileCommand) -> Result<String, Box<dyn std::error::Error>> {
    use cargopit_haptics::shaker_profiles::{ProfileBinding, ShakerProfile, ShakerProfileBook};
    use cli::ProfileCommand;
    use std::path::Path;

    let book_path = match command {
        ProfileCommand::Add { book, .. }
        | ProfileCommand::Bind { book, .. }
        | ProfileCommand::Clone { book, .. }
        | ProfileCommand::Gain { book, .. }
        | ProfileCommand::Mute { book, .. }
        | ProfileCommand::EffectGain { book, .. }
        | ProfileCommand::GroupSet { book, .. }
        | ProfileCommand::GroupAssign { book, .. }
        | ProfileCommand::RouteClear { book, .. }
        | ProfileCommand::RouteSet { book, .. }
        | ProfileCommand::RouteRemove { book, .. }
        | ProfileCommand::Export { book, .. }
        | ProfileCommand::List { book } => Path::new(book),
    };
    let _lock = if matches!(
        command,
        ProfileCommand::Add { .. }
            | ProfileCommand::Bind { .. }
            | ProfileCommand::Clone { .. }
            | ProfileCommand::Gain { .. }
            | ProfileCommand::Mute { .. }
            | ProfileCommand::EffectGain { .. }
            | ProfileCommand::GroupSet { .. }
            | ProfileCommand::GroupAssign { .. }
            | ProfileCommand::RouteClear { .. }
            | ProfileCommand::RouteSet { .. }
            | ProfileCommand::RouteRemove { .. }
    ) {
        Some(lock_profile_book(book_path)?)
    } else {
        None
    };
    if !matches!(command, ProfileCommand::Add { .. }) {
        std::fs::metadata(book_path)?;
    }
    let mut book = ShakerProfileBook::load(book_path)?;
    match command {
        ProfileCommand::List { .. } => return Ok(serde_json::to_string_pretty(&book)?),
        ProfileCommand::Export {
            name,
            output,
            include_routing,
            ..
        } => {
            let profile = book.export_profile(name, *include_routing)?;
            let data = serde_json::to_vec_pretty(&profile.settings)?;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(output)?;
            file.write_all(&data)?;
            return Ok("profile exported".to_owned());
        }
        ProfileCommand::Add { name, settings, .. } => {
            let settings = serde_json::from_reader(std::fs::File::open(settings)?)?;
            book.profiles.push(ShakerProfile {
                name: name.clone(),
                settings,
            });
        }
        ProfileCommand::Bind {
            name, game, car, ..
        } => {
            book.bindings
                .retain(|binding| binding.game != *game || binding.car != *car);
            book.bindings.push(ProfileBinding {
                game: game.clone(),
                car: car.clone(),
                profile: name.clone(),
            });
        }
        ProfileCommand::Clone { source, name, .. } => book.clone_profile(source, name)?,
        ProfileCommand::Gain { name, gain, .. } => book.set_gain(name, gain.parse()?)?,
        ProfileCommand::Mute {
            name,
            effect,
            muted,
            ..
        } => {
            let effect = serde_json::from_value(serde_json::Value::String(effect.clone()))?;
            book.set_effect_mute(name, effect, *muted)?;
        }
        ProfileCommand::EffectGain {
            name, effect, gain, ..
        } => {
            let effect = serde_json::from_value(serde_json::Value::String(effect.clone()))?;
            book.set_effect_gain(name, effect, gain.parse()?)?;
        }
        ProfileCommand::GroupSet {
            name,
            group,
            gain,
            mute,
            solo,
            ..
        } => {
            book.set_group(
                name,
                cargopit_haptics::haptics_replay::GroupMix {
                    name: group.clone(),
                    gain: gain.parse()?,
                    mute: *mute,
                    solo: *solo,
                },
            )?;
        }
        ProfileCommand::GroupAssign {
            name,
            effect,
            group,
            ..
        } => {
            let effect = serde_json::from_value(serde_json::Value::String(effect.clone()))?;
            book.set_effect_group(name, effect, group.as_deref())?;
        }
        ProfileCommand::RouteClear { name, .. } => book.clear_routes(name)?,
        ProfileCommand::RouteSet {
            name,
            effect,
            location,
            channel,
            gain,
            mute,
            solo,
            ..
        } => {
            let route = cargopit_haptics::haptics_replay::Route {
                effect: serde_json::from_value(serde_json::Value::String(effect.clone()))?,
                location: serde_json::from_value(serde_json::Value::String(location.clone()))?,
                channel: channel.parse()?,
                gain: gain.parse()?,
                mute: *mute,
                solo: *solo,
            };
            book.set_route(name, route)?;
        }
        ProfileCommand::RouteRemove {
            name,
            effect,
            location,
            channel,
            ..
        } => {
            let effect = serde_json::from_value(serde_json::Value::String(effect.clone()))?;
            let location = serde_json::from_value(serde_json::Value::String(location.clone()))?;
            book.remove_route(name, effect, location, channel.parse()?)?;
        }
    }
    book.save(book_path)?;
    Ok("profile book saved".to_owned())
}

fn haptics_calibration(parsed: &cli::Invocation) -> ExitCode {
    let result = parsed
        .calibration
        .as_ref()
        .ok_or_else(|| "missing calibration action".into())
        .and_then(run_calibration);
    match result {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("haptics calibration: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_calibration(
    command: &cli::CalibrationCommand,
) -> Result<String, Box<dyn std::error::Error>> {
    use cargopit_config::calibration::{CalibrationBook, MAX_SENSITIVITY};
    use cli::CalibrationCommand;
    use std::path::Path;

    let (path, game, car) = match command {
        CalibrationCommand::Learn {
            path, game, car, ..
        }
        | CalibrationCommand::Reset { path, game, car }
        | CalibrationCommand::Status { path, game, car }
        | CalibrationCommand::Sensitivity {
            path, game, car, ..
        }
        | CalibrationCommand::Freeze {
            path, game, car, ..
        } => (path, game, car),
    };
    if game.trim().is_empty() || car.trim().is_empty() {
        return Err("game and car must not be empty".into());
    }
    let path = Path::new(path);
    let mut book = CalibrationBook::load(path)?;
    let message = match command {
        CalibrationCommand::Status { .. } => {
            return Ok(serde_json::to_string_pretty(
                book.find(game, car).ok_or("calibration not found")?,
            )?);
        }
        CalibrationCommand::Learn { input, .. } => {
            let replay: cargopit_haptics::haptics_replay::Replay =
                serde_json::from_reader(std::fs::File::open(input)?)?;
            let count = replay.learn(book.get_or_insert(game, car))?;
            format!("learned from {count} valid frames")
        }
        CalibrationCommand::Reset { .. } => {
            book.find_mut(game, car)
                .ok_or("calibration not found")?
                .reset();
            "calibration reset".to_owned()
        }
        CalibrationCommand::Freeze { frozen, .. } => {
            book.find_mut(game, car)
                .ok_or("calibration not found")?
                .frozen = *frozen;
            format!("calibration frozen: {frozen}")
        }
        CalibrationCommand::Sensitivity { value, .. } => {
            let value: f64 = value.parse()?;
            if !value.is_finite() || !(0.0..=MAX_SENSITIVITY).contains(&value) {
                return Err(format!("sensitivity must be between 0 and {MAX_SENSITIVITY}").into());
            }
            book.find_mut(game, car)
                .ok_or("calibration not found")?
                .sensitivity = value;
            format!("calibration sensitivity: {value}")
        }
    };
    book.save(path)?;
    Ok(message)
}

fn haptics_replay(parsed: &cli::Invocation) -> ExitCode {
    let result = (|| -> Result<Vec<f32>, Box<dyn std::error::Error>> {
        let input = std::fs::File::open(parsed.replay_input.as_deref().ok_or("missing input")?)?;
        let mut document: serde_json::Value = serde_json::from_reader(input)?;
        if let Some(selection) = &parsed.replay_profile {
            apply_replay_profile(&mut document, selection)?;
        }
        let replay: cargopit_haptics::haptics_replay::Replay = serde_json::from_value(document)?;
        replay.validate()?;
        let calibration = parsed
            .replay_calibration
            .as_ref()
            .map(|selection| -> Result<_, Box<dyn std::error::Error>> {
                let book = cargopit_config::calibration::CalibrationBook::load(
                    std::path::Path::new(&selection.path),
                )?;
                book.find(&selection.game, &selection.car)
                    .cloned()
                    .ok_or_else(|| "calibration not found".into())
            })
            .transpose()?;
        if parsed
            .replay_trace
            .as_ref()
            .is_some_and(|path| Some(path) == parsed.replay_output.as_ref())
        {
            return Err("replay output and trace paths must differ".into());
        }
        let output_path = parsed.replay_output.as_deref().ok_or("missing output")?;
        let output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(output_path)?;
        let mut writer = io::BufWriter::new(output);
        let trace_file = match parsed
            .replay_trace
            .as_ref()
            .map(|path| {
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
            })
            .transpose()
        {
            Ok(trace_file) => trace_file,
            Err(error) => {
                drop(writer);
                std::fs::remove_file(output_path)?;
                return Err(error.into());
            }
        };
        let mut trace_writer = trace_file.map(io::BufWriter::new);
        let peaks = cargopit_haptics::haptics_replay::render_with_trace(
            &replay,
            &mut writer,
            calibration.as_ref(),
            trace_writer.as_mut().map(|writer| writer as &mut dyn Write),
        )?;
        writer.flush()?;
        if let Some(trace) = &mut trace_writer {
            trace.flush()?;
        }
        Ok(peaks)
    })();
    match result {
        Ok(peaks) => {
            let values = peaks
                .iter()
                .map(|peak| format!("{peak:.4}"))
                .collect::<Vec<_>>()
                .join(", ");
            println!("rendered PCM peak: {values}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("haptics replay: {error}");
            ExitCode::FAILURE
        }
    }
}

fn apply_replay_profile(
    document: &mut serde_json::Value,
    selection: &cli::ReplayProfile,
) -> Result<(), Box<dyn std::error::Error>> {
    const TIMELINE_KEYS: [&str; 2] = ["end_ms", "frames"];
    let timeline = document.as_object_mut().ok_or("replay must be an object")?;
    if timeline
        .keys()
        .any(|key| !TIMELINE_KEYS.contains(&key.as_str()))
    {
        return Err("a replay using --profile must contain only end_ms and frames".into());
    }
    let book = cargopit_haptics::shaker_profiles::ShakerProfileBook::load(std::path::Path::new(
        &selection.path,
    ))?;
    let profile = book
        .select(&selection.game, &selection.car)?
        .ok_or("no shaker profile selected")?;
    timeline.extend(profile.settings.clone());
    Ok(())
}

fn play(parsed: &cli::Invocation) -> ExitCode {
    if !prepare_host(parsed) {
        return ExitCode::SUCCESS;
    }
    slog(parsed, Level::Info, games::MSG_GAMELOOP_MODE);
    let mut pulse = open_pulse(parsed);
    if let Some(session) = pulse.as_mut() {
        session.enable_sink_retry();
    }
    let start = simd::ensure();
    slog_simd_ensure(parsed, &start);
    let code = match start.status() {
        EnsureStatus::Ok => {
            let _ = run_discovery(parsed, &mut pulse);
            games::ERROR_NONE
        }
        EnsureStatus::NotInstalled => games::ERROR_SIMD_REQUIRED,
        EnsureStatus::StartFailed => games::ERROR_UNKNOWN,
    };
    log_action_exit(
        parsed,
        code,
        games::game_loop_exit_message,
        games::game_loop_fail_message,
    );
    close_pulse(parsed, pulse);
    ExitCode::SUCCESS
}

struct PlayLoop {
    phase: PlayPhase,
    use_udp: bool,
    map_api: i32,
    simulator_api: i32,
    wait_ms: u64,
    user_stopped: bool,
    releasing: bool,
    sim_exe: u64,
}

struct DeviceLoop {
    loaded: LoadedDevices,
    shaker_trace: Option<shaker_trace::Server>,
    scheduler: scheduler::Scheduler,
    pending: bool,
    tyres: TyreWatch,
}

struct TyreWatch {
    active: bool,
    config_checked: bool,
    calculates_diameter: bool,
    supports_haptics: bool,
    calculates_slip: bool,
}

impl TyreWatch {
    fn new() -> Self {
        Self {
            active: false,
            config_checked: false,
            calculates_diameter: false,
            supports_haptics: false,
            calculates_slip: false,
        }
    }

    fn note(&mut self, flags: TyreSimFlags) {
        self.calculates_diameter = flags.calculates_diameter;
        self.supports_haptics = flags.supports_haptics;
        self.calculates_slip = flags.calculates_slip;
    }
}

struct Observed {
    seen: SeenSim,
    flags: TyreSimFlags,
}

fn run_discovery(parsed: &cli::Invocation, pulse: &mut Option<PulseSession>) -> ExitCode {
    let mut session = GameSession::new();
    let mut snapshot = games::FrameSnapshot::new();
    let mut socket: Option<UdpSocket> = None;
    install_stop_signals();
    let clock = SystemClock::new();
    let _stdin = open_stdin_quit(parsed);
    let control_path = control::socket_path(
        std::env::var(control::RUNTIME_DIR_ENV).ok().as_deref(),
        control::current_uid(),
    );
    let control = open_control(parsed, &control_path);
    let quit_poll = _stdin.is_some();
    let mut devices = DeviceLoop {
        loaded: LoadedDevices::empty(),
        shaker_trace: pulse
            .as_ref()
            .and_then(|_| shaker_trace::Server::start(None)),
        scheduler: scheduler::Scheduler::new(),
        pending: false,
        tyres: TyreWatch::new(),
    };
    let mut play = PlayLoop {
        phase: PlayPhase::Searching,
        use_udp: parsed.force_udp,
        map_api: games::MAP_API_SIMD,
        simulator_api: games::SIMULATOR_API_NONE,
        wait_ms: games::CHECK_INTERVAL_MS,
        user_stopped: false,
        releasing: false,
        sim_exe: 0,
    };
    println!("{}", games::MSG_SEARCHING);
    loop {
        play = poll_once(
            &mut PlayParts {
                session: &mut session,
                snapshot: &mut snapshot,
                socket: &mut socket,
                clock: &clock,
                devices: &mut devices,
                control: control.as_ref(),
                quit_poll,
                pulse,
            },
            play,
            parsed,
        );
        if play.phase == PlayPhase::Exiting {
            slog(parsed, Level::Info, games::MSG_THREADS_STOPPED);
            println!();
            return ExitCode::SUCCESS;
        }
        thread::sleep(Duration::from_millis(play.wait_ms));
    }
}

struct PlayParts<'a> {
    session: &'a mut GameSession,
    snapshot: &'a mut games::FrameSnapshot,
    socket: &'a mut Option<UdpSocket>,
    clock: &'a SystemClock,
    devices: &'a mut DeviceLoop,
    control: Option<&'a std::os::unix::net::UnixListener>,
    quit_poll: bool,
    pulse: &'a mut Option<PulseSession>,
}

fn poll_once(parts: &mut PlayParts<'_>, play: PlayLoop, parsed: &cli::Invocation) -> PlayLoop {
    let force_udp = parsed.force_udp;
    let fps = parsed.fps;
    let mut observed = observe(parts.session, force_udp, false);
    let seen = if play.phase == PlayPhase::Searching {
        slog_requested_bind(parsed, parts.socket);
        if games::simd_map_is_stale(observed.seen.map_api, false) {
            let advancing = parts
                .session
                .daemon_advancing(Duration::from_micros(games::DAEMON_PROBE_US));
            if games::simd_map_is_stale(observed.seen.map_api, advancing) {
                slog(parsed, Level::Debug, games::MSG_SIMD_STALE_DIRECT);
                observed = observe(parts.session, force_udp, true);
                slog_requested_bind(parsed, parts.socket);
            }
        }
        apply_acr_bridge(parts.socket, parsed, observed.seen)
    } else {
        observed.seen
    };
    parts.devices.tyres.note(observed.flags);
    let play = note_sim(play, seen.sim_exe);
    let checking = games::datacheck_still_running(play.phase, play.use_udp);
    let simfree_on_exit =
        play.phase == PlayPhase::Mapping && !parts.devices.loaded.is_empty() && !play.releasing;
    let play = apply_quit(play, parsed, parts.devices.loaded.len(), parts.quit_poll);
    if play.phase == PlayPhase::Exiting {
        return handle_exit(parts, play, parsed, checking, simfree_on_exit);
    }
    let play = apply_control(
        parts.control,
        parts.devices,
        parts.pulse.as_mut(),
        play,
        parsed,
        parts.clock.monotonic_ns(),
    );
    if play.phase == PlayPhase::Exiting {
        return handle_exit(parts, play, parsed, checking, simfree_on_exit);
    }
    if play.releasing {
        return finish_release(parts, play, parsed);
    }
    match play.phase {
        PlayPhase::Searching => match games::search_tick(seen, force_udp, play.user_stopped) {
            PlayAction::StartMapping { use_udp } => {
                parts.devices.pending = true;
                begin_mapping(
                    parts.session,
                    parts.snapshot,
                    parts.socket,
                    parsed,
                    fps,
                    seen,
                    use_udp,
                )
            }
            PlayAction::Wait | PlayAction::Release => searching(play),
        },
        PlayPhase::Mapping => {
            let next = map_or_release(parts, parsed, play, seen, fps);
            if next.phase != PlayPhase::Mapping {
                announce_release(parsed);
                release_configured(
                    parts.devices,
                    parts.pulse.as_mut(),
                    parsed,
                    parts.clock.monotonic_ns(),
                );
                slog_simfree(parsed, parts.session);
                if next.user_stopped {
                    slog(parsed, Level::Info, games::MSG_STOPPED_MAPPING);
                } else {
                    slog(parsed, Level::Info, games::MSG_RESTART_CHECK);
                }
            }
            if next.phase == PlayPhase::Mapping {
                tick_devices(parts, parsed, next.simulator_api);
            }
            next
        }
        PlayPhase::Exiting => play,
    }
}

fn apply_quit(
    play: PlayLoop,
    parsed: &cli::Invocation,
    device_count: usize,
    quit_poll: bool,
) -> PlayLoop {
    let mapping = play.phase == PlayPhase::Mapping;
    let signum = STOP_SIGNAL.swap(STOP_SIGNAL_NONE, Ordering::Relaxed);
    let release_devices = mapping && device_count > 0 && !play.releasing;
    let key = if quit_poll {
        stdin_quit::read_key()
    } else {
        None
    };
    match games::quit_action(key, signum != STOP_SIGNAL_NONE, mapping) {
        games::QuitAction::Continue => play,
        games::QuitAction::Exit => {
            announce_exit(parsed, signum, release_devices);
            PlayLoop {
                phase: PlayPhase::Exiting,
                ..play
            }
        }
        games::QuitAction::Release => {
            println!("{}", games::MSG_USER_STOP);
            slog(parsed, Level::Info, games::MSG_USER_STOP);
            announce_release(parsed);
            PlayLoop {
                user_stopped: true,
                releasing: true,
                ..play
            }
        }
    }
}

fn announce_exit(parsed: &cli::Invocation, signum: i32, release_devices: bool) {
    if signum != STOP_SIGNAL_NONE {
        slog(parsed, Level::Info, &games::signal_stop_message(signum));
    }
    slog(parsed, Level::Info, games::MSG_EXITING);
    if !release_devices {
        return;
    }
    announce_release(parsed);
}

fn announce_release(parsed: &cli::Invocation) {
    slog(parsed, Level::Info, games::MSG_RELEASE_LOOP);
    slog(parsed, Level::Info, games::MSG_RELEASING_DEVICES);
}

fn apply_control(
    control: Option<&std::os::unix::net::UnixListener>,
    devices: &mut DeviceLoop,
    pulse: Option<&mut PulseSession>,
    play: PlayLoop,
    parsed: &cli::Invocation,
    now_ns: u64,
) -> PlayLoop {
    let Some(listener) = control else {
        return play;
    };
    let status = session_view(&play, devices, parsed);
    match control::try_accept(listener, &status) {
        Some(ControlEffect::Stop) => {
            let release_devices =
                play.phase == PlayPhase::Mapping && !devices.loaded.is_empty() && !play.releasing;
            announce_exit(parsed, STOP_SIGNAL_NONE, release_devices);
            PlayLoop {
                phase: PlayPhase::Exiting,
                ..play
            }
        }
        Some(ControlEffect::Reload) => {
            if play.phase == PlayPhase::Mapping {
                slog(parsed, Level::Info, games::MSG_RELOAD);
                announce_release(parsed);
                slog(parsed, Level::Info, games::MSG_RESTART_CHECK);
            }
            release_configured(devices, pulse, parsed, now_ns);
            devices.pending = true;
            searching(PlayLoop {
                user_stopped: false,
                ..play
            })
        }
        Some(ControlEffect::None) | None => play,
    }
}

fn session_view(play: &PlayLoop, devices: &DeviceLoop, parsed: &cli::Invocation) -> SessionStatus {
    let updates = (0..devices.loaded.len())
        .map(|index| devices.loaded.updates(index))
        .sum();
    let overruns = (0..devices.loaded.len())
        .map(|index| devices.loaded.overruns(index))
        .sum();
    let state = match play.phase {
        PlayPhase::Searching => games::STATE_SEARCHING,
        PlayPhase::Mapping => games::STATE_MAPPING,
        PlayPhase::Exiting => games::STATE_EXITING,
    };
    SessionStatus {
        state: state.to_string(),
        releasing: play.releasing,
        paused: play.user_stopped,
        config_index: parsed.config_index,
        sim: games::sim_display_name(play.sim_exe, play.phase == PlayPhase::Exiting),
        devices: devices.loaded.len() as u64,
        updates,
        overruns,
    }
}

fn note_sim(play: PlayLoop, sim_exe: u64) -> PlayLoop {
    PlayLoop { sim_exe, ..play }
}

fn searching(play: PlayLoop) -> PlayLoop {
    PlayLoop {
        phase: PlayPhase::Searching,
        wait_ms: games::CHECK_INTERVAL_MS,
        releasing: false,
        ..play
    }
}

fn handle_exit(
    parts: &mut PlayParts<'_>,
    play: PlayLoop,
    parsed: &cli::Invocation,
    checking: bool,
    simfree: bool,
) -> PlayLoop {
    if checking {
        slog(parsed, Level::Info, games::MSG_STOPPED_CHECKING);
    }
    release_configured(
        parts.devices,
        parts.pulse.as_mut(),
        parsed,
        parts.clock.monotonic_ns(),
    );
    if simfree {
        slog_simfree(parsed, parts.session);
    }
    play
}

fn slog_simfree(parsed: &cli::Invocation, session: &mut GameSession) {
    let code = session.clear_status(SIM_CLEAR_NOT_SIMD);
    slog(parsed, Level::Debug, &games::simfree_returned_message(code));
}

fn finish_release(parts: &mut PlayParts<'_>, play: PlayLoop, parsed: &cli::Invocation) -> PlayLoop {
    release_configured(
        parts.devices,
        parts.pulse.as_mut(),
        parsed,
        parts.clock.monotonic_ns(),
    );
    slog_simfree(parsed, parts.session);
    if play.user_stopped {
        slog(parsed, Level::Info, games::MSG_STOPPED_MAPPING);
    }
    searching(play)
}

fn release_configured(
    devices: &mut DeviceLoop,
    pulse: Option<&mut PulseSession>,
    parsed: &cli::Invocation,
    now_ns: u64,
) {
    if let Some(pulse) = pulse {
        pulse.disconnect_shakers();
    }
    log_notices(parsed, devices.loaded.release(now_ns));
    if let Some(trace) = &devices.shaker_trace {
        trace.set_sources(Vec::new());
    }
    devices.loaded = LoadedDevices::empty();
    devices.scheduler.clear();
    devices.pending = false;
    devices.tyres.active = false;
    devices.tyres.config_checked = false;
}

fn begin_mapping(
    session: &mut GameSession,
    snapshot: &mut games::FrameSnapshot,
    socket: &mut Option<UdpSocket>,
    parsed: &cli::Invocation,
    fps: i32,
    seen: SeenSim,
    use_udp: bool,
) -> PlayLoop {
    if seen.map_api != games::MAP_API_SIMD {
        session.open_publish_map();
    }
    if use_udp {
        slog(parsed, Level::Trace, games::MSG_UDP_RECV_START);
        session.map_live(seen.map_api, true);
        snapshot.publish(session.frame_bytes());
        if socket.is_none() {
            let result = udp::ensure_socket(socket);
            slog_bind(parsed, result);
        }
        slog(parsed, Level::Trace, games::MSG_UDP_RECV_STARTED);
    } else {
        slog_pairs(parsed, games::mapping_start_notices(false, fps));
    }
    PlayLoop {
        phase: PlayPhase::Mapping,
        use_udp,
        map_api: seen.map_api,
        simulator_api: seen.simulator_api,
        wait_ms: if use_udp {
            games::map_interval_ms(fps)
        } else {
            games::MAPPING_START_MS
        },
        user_stopped: false,
        releasing: false,
        sim_exe: seen.sim_exe,
    }
}

fn map_or_release(
    parts: &mut PlayParts<'_>,
    parsed: &cli::Invocation,
    play: PlayLoop,
    seen: SeenSim,
    fps: i32,
) -> PlayLoop {
    if games::mapping_tick(seen) == PlayAction::Release || games::mapping_should_stop(seen) {
        return searching(play);
    }
    if play.use_udp {
        recv_udp(
            parts.session,
            parts.snapshot,
            parts.socket,
            parts.clock,
            parsed,
            play.map_api,
        );
        return PlayLoop {
            wait_ms: games::map_interval_ms(fps),
            ..play
        };
    }
    parts.session.map_live(play.map_api, false);
    parts.snapshot.publish(parts.session.frame_bytes());
    PlayLoop {
        wait_ms: games::map_interval_ms(fps),
        ..play
    }
}

fn slog_requested_bind(parsed: &cli::Invocation, socket: &mut Option<UdpSocket>) {
    if udp::requested_port() == 0 {
        return;
    }
    slog_bind(parsed, udp::ensure_socket(socket));
}

fn slog_bind(parsed: &cli::Invocation, result: i32) {
    slog(
        parsed,
        Level::Info,
        &games::udp_bind_message(i32::from(udp::requested_port()), result),
    );
}

fn slog_pairs(parsed: &cli::Invocation, notices: Vec<(Level, String)>) {
    for (level, message) in notices {
        slog(parsed, level, &message);
    }
}

fn apply_acr_bridge(
    socket: &mut Option<UdpSocket>,
    parsed: &cli::Invocation,
    seen: SeenSim,
) -> SeenSim {
    let physics = std::fs::read(acr::PHYSICS_SHM_PATH).ok();
    let outcome = games::acr_bridge_outcome(
        seen.sim_exe,
        games::TelemetrySource::Auto,
        physics.as_deref(),
    );
    let bind_result = match outcome {
        games::AcrBridgeOutcome::Bridged { .. } => udp::start(i32::from(acr::UDP_PORT), socket),
        _ => games::UDP_BIND_OK,
    };
    if matches!(outcome, games::AcrBridgeOutcome::Bridged { .. }) {
        slog_bind(parsed, bind_result);
    }
    slog_pairs(parsed, games::acr_bridge_notices(outcome, bind_result));
    if matches!(outcome, games::AcrBridgeOutcome::Bridged { .. })
        && bind_result == games::UDP_BIND_OK
    {
        return games::bridged_acr(seen);
    }
    seen
}

fn tick_devices(parts: &mut PlayParts<'_>, parsed: &cli::Invocation, simulator_api: i32) {
    if parts.devices.pending {
        parts.devices.pending = false;
        parts.devices.scheduler.clear();
        if let Some(pulse) = parts.pulse.as_mut() {
            pulse.disconnect_shakers();
        }
        let now_ns = parts.clock.monotonic_ns();
        let supports_haptics = parts.devices.tyres.supports_haptics;
        parts.devices.loaded = load_configured(
            parsed,
            simulator_api,
            now_ns,
            supports_haptics,
            parts.pulse.as_mut(),
        );
        if let Some(trace) = &parts.devices.shaker_trace {
            trace.set_sources(parts.devices.loaded.enable_shaker_trace());
        }
        for index in 0..parts.devices.loaded.len() {
            let fps = parts
                .devices
                .loaded
                .device(index)
                .map(cargopit_devices::SimDevice::fps);
            parts
                .devices
                .scheduler
                .add_device(index, fps.unwrap_or(0) as i32);
        }
        arm_tyre_check(parts.devices, parsed);
    }
    if let Some(pulse) = parts.pulse.as_mut() {
        for event in pulse.reconcile_shakers(parts.clock.monotonic_ms()) {
            let message = match event {
                ShakerEvent::Connected { node, sink } => {
                    format!("Shaker {node} reconnected to {sink}")
                }
                ShakerEvent::Lost { node, sink } => format!(
                    "Shaker {node} disconnected from {sink}; waiting for the configured sink"
                ),
            };
            slog(parsed, Level::Info, &message);
        }
    }
    let due = parts.devices.scheduler.poll(parts.clock.monotonic_ms());
    for event in due {
        match event.kind {
            TimerKind::Device => {
                parts
                    .devices
                    .loaded
                    .record_overruns(event.device_index, event.missed_periods);
                drive_device(parts, parsed, event.device_index);
            }
            TimerKind::TyreDiameter => run_tyre_check(parts, parsed),
        }
    }
}

fn arm_tyre_check(devices: &mut DeviceLoop, parsed: &cli::Invocation) {
    let path = cargopit_config::paths::diameters_path();
    devices.tyres.config_checked = false;
    devices.tyres.active = false;
    let need = tyres::TyreSimNeed {
        calculates_diameter: devices.tyres.calculates_diameter,
        supports_haptics: devices.tyres.supports_haptics,
        calculates_slip: devices.tyres.calculates_slip,
        use_config: tyres::USECONFIG_PLAY,
        has_config_path: tyres::config_path_present(&path),
    };
    if !devices.loaded.needs_tyre_diameter() || !tyres::sim_needs_tyre_diameter(&need) {
        return;
    }
    slog(parsed, Level::Info, games::MSG_TYRE_TIMER_START);
    devices.scheduler.add_tyre_check();
    devices.tyres.active = true;
}

fn run_tyre_check(parts: &mut PlayParts<'_>, parsed: &cli::Invocation) {
    if !parts.devices.tyres.active {
        return;
    }
    let path = cargopit_config::paths::diameters_path();
    let car = tyres::car_bytes(parts.session.frame_bytes()).to_vec();
    let Some(buf) = simapi_sys::SimDataBuf::from_bytes(parts.session.frame_bytes()) else {
        return;
    };
    let mut sim = Telemetry::from_buf(buf);
    let result = tyres::check_tyres(
        &mut sim,
        &tyres::TyreCheckRequest {
            car: &car,
            path: &path,
            config_checked: parts.devices.tyres.config_checked,
        },
    );
    parts.devices.tyres.config_checked = result.config_checked;
    log_notices(parsed, tyre_notices(result.notices));
    if result.updated {
        publish_tyres(parts.session, parts.snapshot, &sim);
    }
    if result.stop_timer {
        parts.devices.tyres.active = false;
    }
}

fn tyre_notices(notices: Vec<(Level, String)>) -> Vec<InitNotice> {
    notices
        .into_iter()
        .map(|(level, message)| InitNotice { level, message })
        .collect()
}

fn publish_tyres(session: &mut GameSession, snapshot: &mut games::FrameSnapshot, sim: &Telemetry) {
    let mut bytes = vec![0u8; sim.byte_len()];
    if !sim.copy_into(&mut bytes) {
        return;
    }
    if session.write_frame(&bytes) {
        snapshot.publish(session.frame_bytes());
    }
}

fn load_configured(
    parsed: &cli::Invocation,
    simulator_api: i32,
    now_ns: u64,
    supports_haptics: bool,
    pulse: Option<&mut PulseSession>,
) -> LoadedDevices {
    let path = games::config_path_for(
        parsed.config_file.as_deref().map(std::path::Path::new),
        parsed.config_dir.as_deref().map(std::path::Path::new),
    );
    let path_text = path.display().to_string();
    slog(
        parsed,
        Level::Info,
        &games::loading_profile_message(&path_text, parsed.config_index),
    );
    let Ok(config) = cargopit_config::config::load_file(&path) else {
        return LoadedDevices::empty();
    };
    let count = i32::try_from(config.profiles.len()).unwrap_or(i32::MAX);
    if let Some(fault) = games::profile_load_fault(count, parsed.config_index) {
        log_profile_fault(parsed, &path_text, parsed.config_index, fault);
        return LoadedDevices::empty();
    }
    let Some(index) = devices::profile_index(config.profiles.len(), parsed.config_index) else {
        return LoadedDevices::empty();
    };
    announce_device_init(
        parsed,
        &config,
        index,
        simulator_api,
        now_ns,
        supports_haptics,
        pulse,
    )
}

fn announce_device_init(
    parsed: &cli::Invocation,
    config: &cargopit_config::config::CargopitConfig,
    index: usize,
    simulator_api: i32,
    now_ns: u64,
    supports_haptics: bool,
    pulse: Option<&mut PulseSession>,
) -> LoadedDevices {
    let devices = &config.profiles[index].devices;
    let device_count = i32::try_from(devices.len()).unwrap_or(i32::MAX);
    let confignum = i32::try_from(index).unwrap_or(i32::MAX);
    slog(parsed, Level::Trace, games::MSG_UI_CONFIG_CHECK);
    slog(
        parsed,
        Level::Trace,
        &games::selected_config_num_message(confignum),
    );
    slog(
        parsed,
        Level::Debug,
        &games::loading_confignum_message(confignum, device_count),
    );
    slog(parsed, Level::Info, games::MSG_PARSING_CONFIG);
    let loaded = devices::open_profile_at(
        config,
        index,
        parsed.disable_audio,
        now_ns,
        supports_haptics,
        pulse,
    );
    log_notices(parsed, loaded.setup_notices);
    slog(
        parsed,
        Level::Info,
        &games::initializing_simdevices_message(simulator_api),
    );
    log_notices(parsed, loaded.notices);
    loaded.devices
}

fn log_notices(parsed: &cli::Invocation, notices: Vec<InitNotice>) {
    for notice in notices {
        slog(parsed, notice.level, &notice.message);
    }
}

fn drive_device(parts: &mut PlayParts<'_>, parsed: &cli::Invocation, index: usize) {
    let frame = current_frame(parts.session);
    log_notices(
        parsed,
        parts
            .devices
            .loaded
            .tick(index, &frame, parts.clock.monotonic_ns()),
    );
}

fn current_frame(session: &GameSession) -> Telemetry {
    match simapi_sys::SimDataBuf::from_bytes(session.frame_bytes()) {
        Some(buf) => Telemetry::from_buf(buf),
        None => Telemetry::new(),
    }
}

fn log_profile_fault(
    parsed: &cli::Invocation,
    path: &str,
    config_index: i32,
    fault: games::ProfileLoadFault,
) {
    match fault {
        games::ProfileLoadFault::NoProfiles => {
            slog(parsed, Level::Error, &games::no_profiles_message(path));
        }
        games::ProfileLoadFault::IndexOutOfRange { configs } => {
            slog(
                parsed,
                Level::Error,
                &games::config_index_range_message(config_index, configs),
            );
        }
    }
    slog(
        parsed,
        Level::Error,
        &games::no_profile_message(config_index),
    );
}

fn recv_udp(
    session: &mut GameSession,
    snapshot: &mut games::FrameSnapshot,
    socket: &Option<UdpSocket>,
    clock: &impl Clock,
    parsed: &cli::Invocation,
    map_api: i32,
) {
    let Some(socket) = socket else {
        return;
    };
    let Some(mut packet) = udp::recv_packet(socket) else {
        return;
    };
    slog(parsed, Level::Trace, games::MSG_UDP_DATA_RECEIVED);
    if udp::ingest(session, &mut packet, map_api, clock) {
        snapshot.publish(session.frame_bytes());
    }
}

fn observe(session: &mut GameSession, force_udp: bool, direct: bool) -> Observed {
    let info = session.detect_with(force_udp, direct, Some(udp::setup_udp));
    Observed {
        seen: SeenSim {
            is_sim_on: info.isSimOn,
            sim_status: session_status(session),
            map_api: info.mapapi as i32,
            simulator_api: info.simulatorapi as i32,
            uses_udp: info.SimUsesUDP,
            sim_exe: info.simulatorexe as u64,
        },
        flags: TyreSimFlags {
            calculates_diameter: info.SimCalculatesTyreDiameter,
            supports_haptics: info.SimSupportsHapticEffects,
            calculates_slip: info.SimCalculatesSlipRatio,
        },
    }
}

fn session_status(session: &mut GameSession) -> i32 {
    session.data_mut().simstatus as i32
}

fn test_mode(parsed: &cli::Invocation) -> ExitCode {
    STOP_SIGNAL.store(STOP_SIGNAL_NONE, Ordering::Relaxed);
    install_stop_signals();
    if !prepare_host(parsed) {
        return ExitCode::SUCCESS;
    }
    slog(parsed, Level::Info, games::MSG_TEST_MODE_BANNER);
    let mut pulse = open_pulse(parsed);
    let code = run_test(parsed, pulse.as_mut());
    log_action_exit(
        parsed,
        code,
        games::test_exit_message,
        games::test_fail_message,
    );
    close_pulse(parsed, pulse);
    let _ = io::stdout().flush();
    ExitCode::SUCCESS
}

fn run_test(parsed: &cli::Invocation, pulse: Option<&mut PulseSession>) -> i32 {
    let path = games::config_path_for(
        parsed.config_file.as_deref().map(std::path::Path::new),
        parsed.config_dir.as_deref().map(std::path::Path::new),
    );
    let config = cargopit_config::config::load_file(&path).ok();
    match testmode::plan(
        config.as_ref(),
        parsed.config_index,
        parsed.device_index,
        parsed.disable_audio,
    ) {
        testmode::Plan::MissingIndex => {
            slog(parsed, Level::Error, testmode::MSG_NO_DEVICES);
            games::ERROR_INVALID_DEV
        }
        testmode::Plan::Empty => {
            slog(parsed, Level::Error, games::MSG_TEST_INDEX);
            games::ERROR_INVALID_DEV
        }
        testmode::Plan::Ready { subjects, .. } if subjects.is_empty() => {
            slog(parsed, Level::Error, testmode::MSG_NO_DEVICES);
            games::ERROR_INVALID_DEV
        }
        testmode::Plan::Ready {
            subjects,
            device_index,
        } => {
            let Some(config) = config.as_ref() else {
                slog(parsed, Level::Error, games::MSG_TEST_INDEX);
                return games::ERROR_INVALID_DEV;
            };
            print_test_script(parsed, config, &subjects, device_index, pulse);
            games::ERROR_NONE
        }
    }
}

fn open_pulse(parsed: &cli::Invocation) -> Option<PulseSession> {
    if parsed.disable_audio {
        return None;
    }
    slog(parsed, Level::Info, games::MSG_PULSE_CONNECTING);
    let session = PulseSession::open();
    match session.outcome() {
        PulseOutcome::Ready => slog(parsed, Level::Info, games::MSG_PULSE_CONNECTED),
        PulseOutcome::ConnectFailed | PulseOutcome::NotCreated => {
            slog(parsed, Level::Error, games::MSG_PULSE_CONNECT_FAILED);
        }
        PulseOutcome::ContextFailed { state } => {
            slog(
                parsed,
                Level::Error,
                &games::pulse_context_failed_message(state),
            );
        }
    }
    Some(session)
}

fn close_pulse(parsed: &cli::Invocation, session: Option<PulseSession>) {
    let Some(session) = session else {
        return;
    };
    let created = session.context_created();
    drop(session);
    if !created {
        return;
    }
    slog(parsed, Level::Trace, games::MSG_PULSE_CONTEXT_FREED);
}

fn prepare_host(parsed: &cli::Invocation) -> bool {
    eprintln!("{}", games::MSG_APPLYING_SETTINGS);
    eprintln!("{}", games::MSG_SETTINGS_APPLIED);
    slog(parsed, Level::Info, games::MSG_CHECKING_DIAMETERS);
    let path = games::config_path_for(
        parsed.config_file.as_deref().map(std::path::Path::new),
        parsed.config_dir.as_deref().map(std::path::Path::new),
    );
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let path_text = path.display().to_string();
    slog(
        parsed,
        Level::Info,
        &games::testing_config_message(&path_text),
    );
    let diameters = games::home_config_file(cargopit_config::keys::DIAMETERS_FILE_NAME);
    slog(
        parsed,
        Level::Debug,
        &games::diameters_debug_message(
            &diameters.display().to_string(),
            games::CONFIG_CHECK_START,
        ),
    );
    match games::inspect_config(&path) {
        Ok(()) => {
            slog(parsed, Level::Info, games::MSG_OPENED_CONFIG);
            true
        }
        Err(issue) => {
            let message = games::config_issue_message(&issue.file, issue.line, &issue.text);
            slog(parsed, Level::Error, &message);
            eprintln!("{message}");
            false
        }
    }
}

fn log_action_exit(
    parsed: &cli::Invocation,
    code: i32,
    success: fn(i32) -> String,
    failure: fn(i32) -> String,
) {
    if code == games::ERROR_NONE {
        slog(parsed, Level::Info, &success(code));
        return;
    }
    slog(parsed, Level::Error, &failure(code));
}

fn print_test_script(
    parsed: &cli::Invocation,
    config: &cargopit_config::config::CargopitConfig,
    subjects: &[testmode::TestSubject],
    device_index: Option<u32>,
    mut pulse: Option<&mut PulseSession>,
) {
    let mut session = GameSession::new();
    let open_error = session.try_open_publish_map();
    let publish = session.map_open();
    if !publish {
        slog(parsed, Level::Warn, &testmode::map_open_warning(open_error));
    }
    let opened_at_ns = SystemClock::new().monotonic_ns();
    let trace = pulse
        .as_ref()
        .and_then(|_| shaker_trace::Server::start(Some(std::process::id())));
    let mut loaded = load_test_devices(
        parsed,
        config,
        device_index,
        opened_at_ns,
        pulse.as_deref_mut(),
    );
    if let Some(trace) = &trace {
        trace.set_sources(loaded.enable_shaker_trace());
    }
    let mut device_frame_count = 0;
    let options = testmode::RunOptions {
        subjects,
        device_index,
        trace: false,
        publish,
    };
    let mut publish_frame = |bytes: &[u8]| {
        let _ = session.publish_bytes(bytes);
    };
    let mut drive_device_frame = |bytes: &[u8]| {
        drive_test_frame(
            parsed,
            &mut loaded,
            bytes,
            opened_at_ns,
            &mut device_frame_count,
        );
    };
    let script = testmode::run_frames_with_device(
        &options,
        &mut |_| STOP_SIGNAL.load(Ordering::Relaxed) != STOP_SIGNAL_NONE,
        &mut publish_frame,
        &mut drive_device_frame,
    );
    if let Some(pulse) = pulse {
        if script.stopped {
            pulse.disconnect_shakers();
        } else {
            pulse.drain_shakers(|| STOP_SIGNAL.load(Ordering::Relaxed) != STOP_SIGNAL_NONE);
        }
    }
    let release_ns =
        opened_at_ns.saturating_add(device_frame_count.saturating_mul(testmode::TICK_NS));
    log_notices(parsed, loaded.release(release_ns));
    for line in script.lines {
        slog(parsed, Level::Info, &line);
    }
}

fn load_test_devices(
    parsed: &cli::Invocation,
    config: &cargopit_config::config::CargopitConfig,
    device_index: Option<u32>,
    opened_at_ns: u64,
    pulse: Option<&mut PulseSession>,
) -> LoadedDevices {
    let Some(profile_index) = devices::profile_index(config.profiles.len(), parsed.config_index)
    else {
        return LoadedDevices::empty();
    };
    if let Some(device_index) = device_index {
        let Some(test_config) = selected_test_config(config, profile_index, device_index) else {
            return LoadedDevices::empty();
        };
        return announce_device_init(
            parsed,
            &test_config,
            profile_index,
            testmode::TEST_SIMULATOR_API,
            opened_at_ns,
            true,
            pulse,
        );
    }
    announce_device_init(
        parsed,
        config,
        profile_index,
        testmode::TEST_SIMULATOR_API,
        opened_at_ns,
        true,
        pulse,
    )
}

fn selected_test_config(
    config: &cargopit_config::config::CargopitConfig,
    profile_index: usize,
    device_index: u32,
) -> Option<cargopit_config::config::CargopitConfig> {
    let selected_index = usize::try_from(device_index).ok()?;
    let mut test_config = config.clone();
    let profile = test_config.profiles.get_mut(profile_index)?;
    let mut selected = profile.devices.get(selected_index)?.clone();
    selected.set_bool(cargopit_config::keys::KEY_ENABLED, true);
    profile.devices = vec![selected];
    Some(test_config)
}

fn drive_test_frame(
    parsed: &cli::Invocation,
    loaded: &mut LoadedDevices,
    bytes: &[u8],
    opened_at_ns: u64,
    frame_count: &mut u64,
) {
    let Some(buf) = simapi_sys::SimDataBuf::from_bytes(bytes) else {
        return;
    };
    let frame = Telemetry::from_buf(buf);
    let now_ns = opened_at_ns.saturating_add((*frame_count).saturating_mul(testmode::TICK_NS));
    for index in 0..loaded.len() {
        let notices = loaded.tick(index, &frame, now_ns);
        log_notices(parsed, notices);
    }
    if !loaded.is_empty() {
        thread::sleep(Duration::from_micros(testmode::TICK_US));
    }
    *frame_count = (*frame_count).saturating_add(1);
}

fn slog_simd_ensure(parsed: &cli::Invocation, start: &EnsureStart) {
    for notice in games::simd_ensure_notices(start) {
        emit_ensure_notice(parsed, notice);
    }
}

fn emit_ensure_notice(parsed: &cli::Invocation, notice: games::EnsureNotice) {
    match notice {
        games::EnsureNotice::Slog(level, message) => slog(parsed, level, &message),
        games::EnsureNotice::Stderr(message) => eprintln!("{message}"),
    }
}

fn open_stdin_quit(parsed: &cli::Invocation) -> Option<stdin_quit::StdinQuit> {
    match stdin_quit::start() {
        stdin_quit::StdinQuitStart::NotTty => {
            slog(parsed, Level::Debug, games::MSG_STDIN_NOT_TTY);
            None
        }
        stdin_quit::StdinQuitStart::Ready(stdin) => Some(stdin),
        stdin_quit::StdinQuitStart::ReadSettingsFailed => {
            slog(parsed, Level::Warn, games::MSG_STDIN_SETTINGS);
            None
        }
        stdin_quit::StdinQuitStart::RawModeFailed => {
            slog(parsed, Level::Warn, games::MSG_STDIN_RAW);
            None
        }
        stdin_quit::StdinQuitStart::PollFailed => {
            slog(parsed, Level::Warn, games::MSG_STDIN_POLL);
            None
        }
    }
}

fn open_control(parsed: &cli::Invocation, path: &str) -> Option<std::os::unix::net::UnixListener> {
    match control::start(path) {
        control::ControlStart::Ready(listener) => {
            slog(parsed, Level::Info, &games::control_listening_message(path));
            Some(listener)
        }
        control::ControlStart::PathTooLong => {
            slog(parsed, Level::Warn, games::MSG_CONTROL_PATH_TOO_LONG);
            None
        }
        control::ControlStart::OwnedByAnother => {
            slog(parsed, Level::Warn, &games::control_owned_message(path));
            None
        }
        control::ControlStart::ListenFailed => {
            slog(
                parsed,
                Level::Warn,
                &games::control_listen_failed_message(path),
            );
            None
        }
    }
}

fn slog(parsed: &cli::Invocation, level: Level, message: &str) {
    let (dir, stem) = log::destination(parsed.log_file.as_deref());
    let stamp = SystemClock::new().wall_stamp();
    let Some(line) = log::emit(parsed.verbosity, level, message, &stamp) else {
        return;
    };
    println!("{line}");
    let _ = log::append(&dir, &stem, &line, &stamp);
}

fn config_tach(parsed: &cli::Invocation) -> ExitCode {
    if !prepare_host(parsed) {
        return ExitCode::SUCCESS;
    }
    let Some(targets) = tach::rpm_targets(parsed.max_revs, parsed.granularity) else {
        eprintln!("{}", tach::min_revs_message());
        return ExitCode::SUCCESS;
    };
    let Some(path) = &parsed.save_file else {
        print!("{}", cli::usage_text());
        return ExitCode::SUCCESS;
    };
    let interactive = io::IsTerminal::is_terminal(&io::stdin());
    let stdin = io::stdin();
    let reader = io::BufReader::new(stdin.lock());
    let mut keys = reader.bytes().map_while(Result::ok);
    let Ok(pulses) = tach::capture(&targets, &mut keys, |event| {
        host_tach_event(event, interactive);
    }) else {
        return ExitCode::SUCCESS;
    };
    let nodes: Vec<tach::TachNode> = targets
        .iter()
        .zip(pulses)
        .map(|(rpm, pulses)| tach::TachNode { rpm: *rpm, pulses })
        .collect();
    if std::fs::write(path, tach::write_xml(parsed.max_revs, &nodes)).is_err() {
        eprintln!("{}", tach::MSG_WRITE_FAILED);
        return ExitCode::SUCCESS;
    }
    settle_tach(interactive);
    let _ = io::stdout().flush();
    ExitCode::SUCCESS
}

fn host_tach_event(event: tach::WizardEvent, interactive: bool) {
    match event {
        tach::WizardEvent::Line(text) => println!("{text}"),
        tach::WizardEvent::Settle => settle_tach(interactive),
        tach::WizardEvent::Show(_) => {}
    }
}

fn settle_tach(interactive: bool) {
    if !interactive {
        return;
    }
    thread::sleep(Duration::from_secs(tach::SETTLE_SECS));
}
