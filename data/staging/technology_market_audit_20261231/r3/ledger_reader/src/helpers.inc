pub(crate) fn typed_int(value: i64) -> Value {
    json!(["int", value.to_string()])
}


pub(crate) fn integer(value: &Value) -> io::Result<i64> {
    if let Some(fields) = value.as_array().filter(|fields| fields.len() == 2 && fields[0].as_str() == Some("int")) {
        if let Some(text) = fields[1].as_str() {
            if let Ok(value) = text.parse::<i64>() {
                if text == value.to_string() { return Ok(value); }
            }
        }
    }
    Err(invalid("invalid transfer integer"))
}

pub(crate) fn number(value: &Value) -> io::Result<f64> {
    if let Ok(value) = integer(value) {
        return Ok(value as f64);
    }
    let bytes = value.as_array().filter(|row| row.len() == 3 && row[0] == "variant_bytes" && row[1].as_u64() == Some(3))
        .and_then(|row| row[2].as_str()).ok_or_else(|| invalid("missing formal transfer float"))?;
    let number = legacy_variant::decode_number(bytes)?;
    if !number.is_finite() {
        return Err(invalid("nonfinite formal transfer float"));
    }
    Ok(number)
}

pub(crate) fn invalid(message: impl Into<String>) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, message.into()) }

