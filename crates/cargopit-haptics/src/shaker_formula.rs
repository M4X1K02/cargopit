//! Isolated JavaScript formula evaluation. This module is not wired to live output.
//!
//! The catalog is deliberately limited to documented property names. Add a property
//! only after verifying its meaning and units against the matching SimHub version.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use rquickjs::{Context, Ctx, Exception, Function, Object, Persistent, Runtime, Value};

/// The version of the property names and semantics exposed by this module.
pub const PROPERTY_CATALOG_VERSION: u32 = 2;
/// SimHub's documented engine RPM property, measured in revolutions per minute.
pub const RPM_PROPERTY: &str = "DataCorePlugin.GameData.NewData.Rpms";
/// SimHub's documented vehicle speed property, in kilometres per hour.
pub const SPEED_KMH_PROPERTY: &str = "DataCorePlugin.GameData.NewData.SpeedKmh";
const MAX_SOURCE_BYTES: usize = 16 * 1024;
const MAX_PROPERTY_NAME_BYTES: usize = 256;
const MEMORY_LIMIT_BYTES: usize = 4 * 1024 * 1024;
const STACK_LIMIT_BYTES: usize = 128 * 1024;
const EVALUATION_TIME_LIMIT: Duration = Duration::from_millis(20);

/// A property whose semantics are included in [`PROPERTY_CATALOG_VERSION`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FormulaProperty {
    Rpm,
    SpeedKmh,
}

impl FormulaProperty {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name {
            RPM_PROPERTY => Some(Self::Rpm),
            SPEED_KMH_PROPERTY => Some(Self::SpeedKmh),
            _ => None,
        }
    }
}

/// A diagnostic from compiling or evaluating a formula.
#[derive(Clone, Debug, PartialEq)]
pub enum FormulaError {
    SourceTooLong,
    InvalidTelemetry(FormulaProperty),
    MissingProperty(FormulaProperty),
    UnknownProperty(String),
    InvalidOutput,
    TimeLimit,
    /// A syntax error, unsupported helper, resource limit, or JavaScript exception.
    JavaScriptError,
    EngineUnavailable,
}

#[derive(Default)]
struct PropertyState {
    rpm: Option<f64>,
    speed_kmh: Option<f64>,
    diagnostic: Option<FormulaError>,
}

impl PropertyState {
    fn get(&mut self, name: &str) -> Result<f64, FormulaError> {
        if let Some(property) = FormulaProperty::from_name(name) {
            let value = match property {
                FormulaProperty::Rpm => self.rpm,
                FormulaProperty::SpeedKmh => self.speed_kmh,
            };
            return value.ok_or(FormulaError::MissingProperty(property));
        }
        let name = if name.len() > MAX_PROPERTY_NAME_BYTES {
            "<property name too long>".to_owned()
        } else {
            name.to_owned()
        };
        Err(FormulaError::UnknownProperty(name))
    }
}

/// One isolated script and its persistent `root` object.
///
/// Each instance has its own engine, memory budget, global scope and `root`.
/// Only values passed to `evaluate` are available to `$prop`; no host I/O,
/// module loader, or asynchronous job runner is provided.
pub struct JavaScriptFormula {
    // Persistent values must drop before their context and runtime.
    constructor: Persistent<Function<'static>>,
    source: String,
    context: Context,
    _runtime: Runtime,
    properties: Rc<RefCell<PropertyState>>,
    deadline: Rc<Cell<Option<Instant>>>,
    interrupted: Rc<Cell<bool>>,
}

impl JavaScriptFormula {
    /// Prepare an isolated engine without compiling or executing the source.
    pub fn new(source: &str) -> Result<Self, FormulaError> {
        if source.len() > MAX_SOURCE_BYTES {
            return Err(FormulaError::SourceTooLong);
        }
        let runtime = Runtime::new().map_err(|_| FormulaError::EngineUnavailable)?;
        // rquickjs's default allocator is required for its memory limit to work.
        runtime.set_memory_limit(MEMORY_LIMIT_BYTES);
        runtime.set_max_stack_size(STACK_LIMIT_BYTES);
        let deadline = Rc::new(Cell::new(Some(Instant::now() + EVALUATION_TIME_LIMIT)));
        let interrupted = Rc::new(Cell::new(false));
        let interrupt_deadline = Rc::clone(&deadline);
        let interrupt_flag = Rc::clone(&interrupted);
        runtime.set_interrupt_handler(Some(Box::new(move || {
            let expired = interrupt_deadline
                .get()
                .is_some_and(|end| Instant::now() >= end);
            if expired {
                interrupt_flag.set(true);
            }
            expired
        })));
        let context = Context::full(&runtime).map_err(|_| FormulaError::EngineUnavailable)?;
        let properties = Rc::new(RefCell::new(PropertyState::default()));
        let callback_state = Rc::clone(&properties);
        let constructor = context.with(|ctx| {
            let globals = ctx.globals();
            globals.set("root", Object::new(ctx.clone())?)?;
            let prop = Function::new(ctx.clone(), move |ctx: Ctx<'_>, name: String| {
                let mut state = callback_state.borrow_mut();
                match state.get(&name) {
                    Ok(value) => Ok(value),
                    Err(error) => {
                        state.diagnostic = Some(error);
                        Err(Exception::throw_message(
                            &ctx,
                            "unavailable telemetry property",
                        ))
                    }
                }
            })?;
            globals.set("$prop", prop)?;
            let constructor: Function<'_> = globals.get("Function")?;
            Ok::<_, rquickjs::Error>(Persistent::save(&ctx, constructor))
        });
        deadline.set(None);
        if interrupted.get() {
            return Err(FormulaError::TimeLimit);
        }
        let constructor = constructor.map_err(|_| FormulaError::JavaScriptError)?;
        Ok(Self {
            constructor,
            source: source.to_owned(),
            context,
            _runtime: runtime,
            properties,
            deadline,
            interrupted,
        })
    }

    /// Evaluate with an explicit snapshot; absent and non-finite properties are errors.
    /// A script must return a finite JavaScript number.
    pub fn evaluate(&mut self, values: &[(FormulaProperty, f64)]) -> Result<f64, FormulaError> {
        let mut state = PropertyState::default();
        for &(property, value) in values {
            if !value.is_finite() {
                return Err(FormulaError::InvalidTelemetry(property));
            }
            match property {
                FormulaProperty::Rpm => state.rpm = Some(value),
                FormulaProperty::SpeedKmh => state.speed_kmh = Some(value),
            }
        }
        *self.properties.borrow_mut() = state;
        self.interrupted.set(false);
        self.deadline
            .set(Some(Instant::now() + EVALUATION_TIME_LIMIT));
        let result = self.context.with(|ctx| {
            // QuickJS may execute a malformed constructor body during compilation, so
            // construction and invocation both occur under the evaluation deadline.
            let constructor = self.constructor.clone().restore(&ctx)?;
            let function: Function<'_> = constructor.call((self.source.as_str(),))?;
            let value: Value<'_> = function.call(())?;
            Ok::<_, rquickjs::Error>(value.as_number())
        });
        let deadline_expired = self.deadline.get().is_some_and(|end| Instant::now() >= end);
        self.deadline.set(None);
        if self.interrupted.get() || deadline_expired {
            return Err(FormulaError::TimeLimit);
        }
        if let Some(error) = self.properties.borrow_mut().diagnostic.take() {
            return Err(error);
        }
        let number = result.map_err(|_| FormulaError::JavaScriptError)?;
        number
            .filter(|value| value.is_finite())
            .ok_or(FormulaError::InvalidOutput)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documented_property_uses_only_the_supplied_snapshot() {
        let mut formula =
            JavaScriptFormula::new(&format!("return $prop('{RPM_PROPERTY}') / 100;")).unwrap();
        assert_eq!(
            formula.evaluate(&[(FormulaProperty::Rpm, 3200.0)]),
            Ok(32.0)
        );
        assert_eq!(
            formula.evaluate(&[]),
            Err(FormulaError::MissingProperty(FormulaProperty::Rpm))
        );
        assert_eq!(
            formula.evaluate(&[(FormulaProperty::Rpm, f64::NAN)]),
            Err(FormulaError::InvalidTelemetry(FormulaProperty::Rpm))
        );
    }

    #[test]
    fn speed_property_distinguishes_stopped_from_missing() {
        let mut formula =
            JavaScriptFormula::new(&format!("return $prop('{SPEED_KMH_PROPERTY}');")).unwrap();
        assert_eq!(
            formula.evaluate(&[(FormulaProperty::SpeedKmh, 0.0)]),
            Ok(0.0)
        );
        assert_eq!(
            formula.evaluate(&[(FormulaProperty::SpeedKmh, 123.0)]),
            Ok(123.0)
        );
        assert_eq!(
            formula.evaluate(&[]),
            Err(FormulaError::MissingProperty(FormulaProperty::SpeedKmh))
        );
        assert_eq!(
            formula.evaluate(&[(FormulaProperty::SpeedKmh, f64::INFINITY)]),
            Err(FormulaError::InvalidTelemetry(FormulaProperty::SpeedKmh))
        );
    }

    #[test]
    fn root_persists_per_instance() {
        let source = "root.count = (root.count || 0) + 1; return root.count;";
        let mut first = JavaScriptFormula::new(source).unwrap();
        let mut second = JavaScriptFormula::new(source).unwrap();
        assert_eq!(first.evaluate(&[]), Ok(1.0));
        assert_eq!(first.evaluate(&[]), Ok(2.0));
        assert_eq!(second.evaluate(&[]), Ok(1.0));
    }

    #[test]
    fn errors_and_invalid_outputs_are_diagnostic() {
        let mut unknown =
            JavaScriptFormula::new("try { $prop('unknown'); } catch(e) {} return 1;").unwrap();
        assert_eq!(
            unknown.evaluate(&[]),
            Err(FormulaError::UnknownProperty("unknown".to_owned()))
        );
        for source in [
            "return NaN;",
            "return Infinity;",
            "return null;",
            "return '12';",
            "return Promise.resolve(1);",
        ] {
            assert_eq!(
                JavaScriptFormula::new(source).unwrap().evaluate(&[]),
                Err(FormulaError::InvalidOutput)
            );
        }
        assert_eq!(
            JavaScriptFormula::new("return (;").unwrap().evaluate(&[]),
            Err(FormulaError::JavaScriptError)
        );
    }

    #[test]
    fn execution_and_resource_limits_are_enforced() {
        let mut looping =
            JavaScriptFormula::new("try { while (true) {} } catch (e) {} return 1;").unwrap();
        assert_eq!(looping.evaluate(&[]), Err(FormulaError::TimeLimit));
        let mut regex = JavaScriptFormula::new(
            "return /^(a+)+$/.test('aaaaaaaaaaaaaaaaaaaaaaaaaaaa!') ? 1 : 0;",
        )
        .unwrap();
        assert_eq!(regex.evaluate(&[]), Err(FormulaError::TimeLimit));
        let mut recursion =
            JavaScriptFormula::new("function f() { return f(); } return f();").unwrap();
        assert!(recursion.evaluate(&[]).is_err());
        let mut allocation =
            JavaScriptFormula::new("return new ArrayBuffer(100000000).byteLength;").unwrap();
        assert!(allocation.evaluate(&[]).is_err());
        let mut growth = JavaScriptFormula::new(
            "root.parts = root.parts || []; root.parts.push(new ArrayBuffer(300000)); return root.parts.length;",
        ).unwrap();
        let results: Vec<_> = (0..32).map(|_| growth.evaluate(&[])).collect();
        assert!(
            results.iter().any(Result::is_err),
            "persistent root must obey the memory limit"
        );
        let mut malformed = JavaScriptFormula::new("}()); while (true) {} (function(){").unwrap();
        assert_eq!(malformed.evaluate(&[]), Err(FormulaError::TimeLimit));
        assert!(matches!(
            JavaScriptFormula::new(&" ".repeat(MAX_SOURCE_BYTES + 1)),
            Err(FormulaError::SourceTooLong)
        ));
    }

    #[test]
    fn host_capabilities_are_not_exposed() {
        for name in [
            "require", "fetch", "process", "std", "os", "window", "document",
        ] {
            let source = format!("return typeof {name} === 'undefined' ? 1 : 0;");
            assert_eq!(
                JavaScriptFormula::new(&source).unwrap().evaluate(&[]),
                Ok(1.0)
            );
        }
    }
}
