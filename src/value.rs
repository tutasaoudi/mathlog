use crate::ast::Type;
use crate::error::{MathlogError, Result};
use std::fmt;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    I32(i32),
    I64(i64),
    U8(u8),
    F64(f64),
    Bool(bool),
    String(String),
    Array(SharedArray),
    Struct { name: String, fields: Vec<(String, Value)> },
    Enum { variant: String, payload: Option<Vec<Value>> },
    Nil,
}

/// Shared, immutable-by-default array with copy-on-write writes.
/// Reads are O(1) (shared Arc); a write on a uniquely-owned array is O(1) in place,
/// and on a shared array it clones once and rebinds the owner (preserving value semantics).
#[derive(Clone, Debug)]
pub struct SharedArray(Arc<Mutex<Vec<Value>>>);

impl SharedArray {
    pub fn new(v: Vec<Value>) -> Self { SharedArray(Arc::new(Mutex::new(v))) }
    pub fn len(&self) -> usize { self.0.lock().unwrap().len() }
    pub fn first_type(&self) -> Option<Type> { self.0.lock().unwrap().first().and_then(|e| e.scalar_type()) }
    pub fn unique(&self) -> bool { Arc::strong_count(&self.0) == 1 }
    pub fn get(&self, i: usize) -> Option<Value> { self.0.lock().unwrap().get(i).cloned() }
    pub fn to_vec(&self) -> Vec<Value> { self.0.lock().unwrap().to_vec() }
    pub fn write_in_place(&self, i: usize, v: Value) { self.0.lock().unwrap()[i] = v; }
    pub fn display_string(&self) -> String {
        let body = self.0.lock().unwrap().iter().map(Value::display_string).collect::<Vec<_>>().join(", ");
        format!("[{body}]")
    }
}

impl PartialEq for SharedArray {
    fn eq(&self, o: &Self) -> bool { *self.0.lock().unwrap() == *o.0.lock().unwrap() }
}

impl Value {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::I32(_) => "i32",
            Self::I64(_) => "i64",
            Self::U8(_) => "u8",
            Self::F64(_) => "f64",
            Self::Bool(_) => "bool",
            Self::String(_) => "string",
            Self::Array(_) => "array",
            Self::Struct { .. } => "struct",
            Self::Enum { .. } => "enum",
            Self::Nil => "nil",
        }
    }

    pub fn scalar_type(&self) -> Option<Type> {
        match self {
            Self::I32(_) => Some(Type::I32),
            Self::I64(_) => Some(Type::I64),
            Self::U8(_) => Some(Type::U8),
            Self::F64(_) => Some(Type::F64),
            Self::Bool(_) => Some(Type::Bool),
            Self::String(_) => Some(Type::String),
            Self::Array(_) | Self::Struct { .. } | Self::Enum { .. } | Self::Nil => None,
        }
    }

    pub fn display_string(&self) -> String {
        match self {
            Self::I32(value) => value.to_string(),
            Self::I64(value) => value.to_string(),
            Self::U8(value) => value.to_string(),
            Self::F64(value) => value.to_string(),
            Self::Bool(value) => value.to_string(),
            Self::String(value) => value.clone(),
            Self::Array(a) => a.display_string(),
            Self::Struct { name, fields } => {
                let body = fields
                    .iter()
                    .map(|(key, value)| format!("{key}: {}", value.display_string()))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{name} {{ {body} }}")
            }
            Self::Enum { variant, payload } => match payload {
                None => variant.clone(),
                Some(values) => {
                    let body = values
                        .iter()
                        .map(Self::display_string)
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("{variant}({body})")
                }
            },
            Self::Nil => "nil".to_string(),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.display_string())
    }
}

/// Explicit, checked conversions used at annotated bindings and parameters.
/// Arithmetic does not silently change an integer type; see interpreter.rs.
pub fn coerce_to_type(value: Value, ty: &Type) -> Result<Value> {
    let converted = match (value, ty) {
        (Value::I32(value), Type::I32) => Value::I32(value),
        (Value::I64(value), Type::I32) => Value::I32(i32::try_from(value).map_err(|_| {
            MathlogError::new(format!("integer {value} does not fit in i32"))
        })?),
        (Value::U8(value), Type::I32) => Value::I32(i32::from(value)),
        (Value::I32(value), Type::I64) => Value::I64(i64::from(value)),
        (Value::I64(value), Type::I64) => Value::I64(value),
        (Value::U8(value), Type::I64) => Value::I64(i64::from(value)),
        (Value::U8(value), Type::U8) => Value::U8(value),
        (Value::I32(value), Type::U8) => Value::U8(u8::try_from(value).map_err(|_| {
            MathlogError::new(format!("integer {value} does not fit in u8"))
        })?),
        (Value::I64(value), Type::U8) => Value::U8(u8::try_from(value).map_err(|_| {
            MathlogError::new(format!("integer {value} does not fit in u8"))
        })?),
        (Value::F64(value), Type::F64) => Value::F64(value),
        (Value::I32(value), Type::F64) => Value::F64(f64::from(value)),
        (Value::I64(value), Type::F64) => Value::F64(value as f64),
        (Value::U8(value), Type::F64) => Value::F64(f64::from(value)),
        (Value::Bool(value), Type::Bool) => Value::Bool(value),
        (Value::String(value), Type::String) => Value::String(value),
        // Tableau : chaque élément est converti vers le type d'élément déclaré.
        (Value::Array(items), Type::Array(element)) => {
            let converted = items
                .to_vec()
                .into_iter()
                .map(|v| coerce_to_type(v, element))
                .collect::<Result<Vec<_>>>()?;
            Value::Array(SharedArray::new(converted))
        }
        (other, ty) => {
            return Err(MathlogError::new(format!(
                "cannot convert {} to {}",
                other.type_name(),
                ty.name()
            )))
        }
    };
    Ok(converted)
}

/// Assignment keeps the binding's existing scalar type.
pub fn coerce_like(value: Value, current: &Value) -> Result<Value> {
    if let Some(ty) = current.scalar_type() {
        let current_is_float = matches!(current, Value::F64(_));
        let value_is_float = matches!(&value, Value::F64(_));
        let float_to_integer = current_is_float != value_is_float;
        if float_to_integer {
            return Err(MathlogError::new(
                "assignment between integer and f64 requires an explicit conversion at a typed boundary",
            ));
        }
        coerce_to_type(value, &ty)
    } else if std::mem::discriminant(&value) == std::mem::discriminant(current) {
        Ok(value)
    } else {
        Err(MathlogError::new(format!(
            "cannot assign {} to {}",
            value.type_name(),
            current.type_name()
        )))
    }
}
