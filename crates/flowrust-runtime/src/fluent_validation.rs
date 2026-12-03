use crate::error::{ApiError, ValidationFailure};

/// Resultado acumulado de reglas FluentValidation.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ValidationResult {
    pub errors: Vec<ValidationFailure>,
}

impl ValidationResult {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }

    pub fn add(
        &mut self,
        campo: impl Into<String>,
        codigo: impl Into<String>,
        mensaje: impl Into<String>,
    ) {
        self.errors.push(ValidationFailure {
            campo: campo.into(),
            codigo: codigo.into(),
            mensaje: mensaje.into(),
        });
    }

    pub fn merge(&mut self, other: ValidationResult) {
        self.errors.extend(other.errors);
    }

    pub fn into_result(self) -> Result<(), ApiError> {
        if self.errors.is_empty() {
            Ok(())
        } else {
            Err(ApiError::validation_errors(self.errors))
        }
    }
}

/// Adaptador polimórfico para que `rule_for(campo, &valor)` funcione uniformemente
/// sobre cadenas, números, colecciones y opcionales manteniendo `&T` tipado para `.must(...)`.
pub trait FluentField {
    fn as_str_opt(&self) -> Option<&str> {
        None
    }
    fn as_f64_opt(&self) -> Option<f64> {
        None
    }
    fn as_len_opt(&self) -> Option<usize> {
        None
    }
}

impl FluentField for str {
    fn as_str_opt(&self) -> Option<&str> {
        Some(self)
    }
    fn as_len_opt(&self) -> Option<usize> {
        Some(self.chars().count())
    }
}

impl FluentField for String {
    fn as_str_opt(&self) -> Option<&str> {
        Some(self.as_str())
    }
    fn as_len_opt(&self) -> Option<usize> {
        Some(self.chars().count())
    }
}

impl FluentField for &str {
    fn as_str_opt(&self) -> Option<&str> {
        Some(self)
    }
    fn as_len_opt(&self) -> Option<usize> {
        Some(self.chars().count())
    }
}

impl FluentField for i64 {
    fn as_f64_opt(&self) -> Option<f64> {
        Some(*self as f64)
    }
}

impl FluentField for i32 {
    fn as_f64_opt(&self) -> Option<f64> {
        Some(*self as f64)
    }
}

impl FluentField for usize {
    fn as_f64_opt(&self) -> Option<f64> {
        Some(*self as f64)
    }
}

impl FluentField for f64 {
    fn as_f64_opt(&self) -> Option<f64> {
        Some(*self)
    }
}

impl FluentField for f32 {
    fn as_f64_opt(&self) -> Option<f64> {
        Some(*self as f64)
    }
}

impl<T> FluentField for Vec<T> {
    fn as_len_opt(&self) -> Option<usize> {
        Some(self.len())
    }
}

impl<T> FluentField for [T] {
    fn as_len_opt(&self) -> Option<usize> {
        Some(self.len())
    }
}

impl<T: FluentField> FluentField for Option<T> {
    fn as_str_opt(&self) -> Option<&str> {
        self.as_ref().and_then(|v| v.as_str_opt())
    }
    fn as_f64_opt(&self) -> Option<f64> {
        self.as_ref().and_then(|v| v.as_f64_opt())
    }
    fn as_len_opt(&self) -> Option<usize> {
        self.as_ref().and_then(|v| v.as_len_opt())
    }
}

/// Motor principal de FluentValidation en FlowRust.
#[derive(Debug, Default)]
pub struct FluentValidator {
    result: ValidationResult,
}

impl FluentValidator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn rule_for<'a, 'v, T: FluentField + ?Sized>(
        &'v mut self,
        field: &'a str,
        value: &'a T,
    ) -> RuleBuilder<'a, 'v, T> {
        let start_idx = self.result.errors.len();
        RuleBuilder {
            field,
            value,
            validator: self,
            start_idx,
            active: true,
        }
    }

    pub fn when(&mut self, condition: bool, f: impl FnOnce(&mut Self)) -> &mut Self {
        if condition {
            f(self);
        }
        self
    }

    pub fn unless(&mut self, condition: bool, f: impl FnOnce(&mut Self)) -> &mut Self {
        if !condition {
            f(self);
        }
        self
    }

    pub fn into_result(self) -> ValidationResult {
        self.result
    }

    pub fn finish(self) -> Result<(), ApiError> {
        self.result.into_result()
    }
}

/// Constructor fluido de reglas encadenables para un campo.
pub struct RuleBuilder<'a, 'v, T: FluentField + ?Sized> {
    field: &'a str,
    value: &'a T,
    validator: &'v mut FluentValidator,
    start_idx: usize,
    active: bool,
}

impl<'a, 'v, T: FluentField + ?Sized> RuleBuilder<'a, 'v, T> {
    fn push_error(&mut self, code: &str, message: impl Into<String>) {
        if self.active {
            self.validator.result.add(self.field, code, message);
        }
    }

    pub fn not_empty(mut self) -> Self {
        if let Some(s) = self.value.as_str_opt() {
            if s.trim().is_empty() {
                self.push_error("NOT_EMPTY", "El campo no puede estar vacío");
            }
        } else if let Some(len) = self.value.as_len_opt() {
            if len == 0 {
                self.push_error("NOT_EMPTY", "La colección no puede estar vacía");
            }
        }
        self
    }

    pub fn not_blank(mut self) -> Self {
        if let Some(s) = self.value.as_str_opt()
            && s.trim().is_empty()
        {
            self.push_error("NOT_BLANK", "El campo no puede contener solo espacios");
        }
        self
    }

    pub fn min_len(mut self, min: usize) -> Self {
        if let Some(s) = self.value.as_str_opt() {
            if s.trim().chars().count() < min {
                self.push_error(
                    "MIN_LENGTH",
                    format!("Debe tener al menos {min} caracteres"),
                );
            }
        } else if let Some(len) = self.value.as_len_opt()
            && len < min
        {
            self.push_error(
                "MIN_ITEMS",
                format!("Debe contener al menos {min} elementos"),
            );
        }
        self
    }

    pub fn max_len(mut self, max: usize) -> Self {
        if let Some(s) = self.value.as_str_opt() {
            if s.chars().count() > max {
                self.push_error("MAX_LENGTH", format!("No debe exceder {max} caracteres"));
            }
        } else if let Some(len) = self.value.as_len_opt()
            && len > max
        {
            self.push_error(
                "MAX_ITEMS",
                format!("No debe exceder {max} elementos"),
            );
        }
        self
    }

    pub fn length_between(self, min: usize, max: usize) -> Self {
        self.min_len(min).max_len(max)
    }

    pub fn min_items(self, min: usize) -> Self {
        self.min_len(min)
    }

    pub fn max_items(self, max: usize) -> Self {
        self.max_len(max)
    }

    pub fn email(mut self) -> Self {
        if let Some(s) = self.value.as_str_opt() {
            let trimmed = s.trim();
            let valid = if let Some((local, domain)) = trimmed.split_once('@') {
                !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')
            } else {
                false
            };
            if !valid {
                self.push_error("INVALID_EMAIL", "Debe ser un correo electrónico válido");
            }
        }
        self
    }

    pub fn starts_with(mut self, prefix: &str) -> Self {
        if let Some(s) = self.value.as_str_opt()
            && !s.starts_with(prefix)
        {
            self.push_error("STARTS_WITH", format!("Debe comenzar con '{prefix}'"));
        }
        self
    }

    pub fn ends_with(mut self, suffix: &str) -> Self {
        if let Some(s) = self.value.as_str_opt()
            && !s.ends_with(suffix)
        {
            self.push_error("ENDS_WITH", format!("Debe terminar con '{suffix}'"));
        }
        self
    }

    pub fn contains(mut self, sub: &str) -> Self {
        if let Some(s) = self.value.as_str_opt()
            && !s.contains(sub)
        {
            self.push_error("CONTAINS", format!("Debe contener '{sub}'"));
        }
        self
    }

    pub fn alphanumeric(mut self) -> Self {
        if let Some(s) = self.value.as_str_opt()
            && !s.chars().all(|c| c.is_alphanumeric())
        {
            self.push_error("ALPHANUMERIC", "Solo se permiten caracteres alfanuméricos");
        }
        self
    }

    pub fn digits_only(mut self) -> Self {
        if let Some(s) = self.value.as_str_opt()
            && (s.is_empty() || !s.chars().all(|c| c.is_ascii_digit()))
        {
            self.push_error("DIGITS_ONLY", "Solo se permiten dígitos numéricos");
        }
        self
    }

    pub fn equal_to(mut self, expected: &str, mensaje: impl Into<String>) -> Self {
        if let Some(s) = self.value.as_str_opt()
            && s != expected
        {
            self.push_error("EQUAL_TO", mensaje);
        }
        self
    }

    pub fn not_equal_to(mut self, forbidden: &str, mensaje: impl Into<String>) -> Self {
        if let Some(s) = self.value.as_str_opt()
            && s == forbidden
        {
            self.push_error("NOT_EQUAL_TO", mensaje);
        }
        self
    }

    pub fn greater_than<N: Into<f64> + std::fmt::Display + Copy>(mut self, min: N) -> Self {
        if let Some(v) = self.value.as_f64_opt()
            && v <= min.into()
        {
            self.push_error("GREATER_THAN", format!("Debe ser mayor que {min}"));
        }
        self
    }

    pub fn greater_than_or_equal<N: Into<f64> + std::fmt::Display + Copy>(mut self, min: N) -> Self {
        if let Some(v) = self.value.as_f64_opt()
            && v < min.into()
        {
            self.push_error(
                "GREATER_THAN_OR_EQUAL",
                format!("Debe ser mayor o igual que {min}"),
            );
        }
        self
    }

    pub fn less_than<N: Into<f64> + std::fmt::Display + Copy>(mut self, max: N) -> Self {
        if let Some(v) = self.value.as_f64_opt()
            && v >= max.into()
        {
            self.push_error("LESS_THAN", format!("Debe ser menor que {max}"));
        }
        self
    }

    pub fn less_than_or_equal<N: Into<f64> + std::fmt::Display + Copy>(mut self, max: N) -> Self {
        if let Some(v) = self.value.as_f64_opt()
            && v > max.into()
        {
            self.push_error(
                "LESS_THAN_OR_EQUAL",
                format!("Debe ser menor o igual que {max}"),
            );
        }
        self
    }

    pub fn inclusive_between<N: Into<f64> + std::fmt::Display + Copy>(
        mut self,
        min: N,
        max: N,
    ) -> Self {
        if let Some(v) = self.value.as_f64_opt()
            && (v < min.into() || v > max.into())
        {
            self.push_error(
                "INCLUSIVE_BETWEEN",
                format!("Debe estar entre {min} y {max}"),
            );
        }
        self
    }

    pub fn exclusive_between<N: Into<f64> + std::fmt::Display + Copy>(
        mut self,
        min: N,
        max: N,
    ) -> Self {
        if let Some(v) = self.value.as_f64_opt()
            && (v <= min.into() || v >= max.into())
        {
            self.push_error(
                "EXCLUSIVE_BETWEEN",
                format!("Debe estar estrictamente entre {min} y {max}"),
            );
        }
        self
    }

    pub fn must<F>(mut self, predicate: F, mensaje: impl Into<String>) -> Self
    where
        F: FnOnce(&T) -> bool,
    {
        if self.active && !predicate(self.value) {
            self.push_error("CUSTOM_RULE", mensaje);
        }
        self
    }

    pub fn when(mut self, condition: bool) -> Self {
        if !condition {
            self.active = false;
            self.validator.result.errors.truncate(self.start_idx);
        }
        self
    }

    pub fn unless(self, condition: bool) -> Self {
        self.when(!condition)
    }

    pub fn with_message(self, mensaje: impl Into<String>) -> Self {
        let msg = mensaje.into();
        for err in &mut self.validator.result.errors[self.start_idx..] {
            err.mensaje = msg.clone();
        }
        self
    }

    pub fn with_code(self, codigo: impl Into<String>) -> Self {
        if let Some(last) = self.validator.result.errors[self.start_idx..].last_mut() {
            last.codigo = codigo.into();
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accumulates_multiple_field_errors_and_supports_when_and_with_message() {
        let email = "invalido".to_string();
        let password = "123".to_string();
        let age: i64 = 15;
        let tags: Vec<String> = vec![];

        let mut v = FluentValidator::new();
        v.rule_for("email", &email).not_empty().email();
        v.rule_for("password", &password)
            .min_len(8)
            .with_message("Mínimo 8 caracteres");
        v.rule_for("age", &age).inclusive_between(18, 99);
        v.rule_for("tags", &tags).min_items(1).when(false);

        let err = v.finish().unwrap_err();
        let body = err.to_body();
        assert_eq!(body.codigo, "VALIDATION_ERROR");
        let errores = body.detalles.unwrap()["errores"].as_array().unwrap().clone();
        assert_eq!(errores.len(), 3);
        assert_eq!(errores[0]["campo"], "email");
        assert_eq!(errores[0]["codigo"], "INVALID_EMAIL");
        assert_eq!(errores[1]["campo"], "password");
        assert_eq!(errores[1]["mensaje"], "Mínimo 8 caracteres");
        assert_eq!(errores[2]["campo"], "age");
        assert_eq!(errores[2]["codigo"], "INCLUSIVE_BETWEEN");
    }
}
