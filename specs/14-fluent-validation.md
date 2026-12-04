# Especificación 14: FluentValidation Nativo (`validator` + `ValidationResult`)

FlowRust incorpora un sistema de validación fluida inspirado en `FluentValidation`, integrado directamente con `Validatable`, `ValidatedJson[T]` y el compilador `.fr`.

---

## 1. Sintaxis Declarativa y Fluida (`validator ... for ...`)

```flowrust
struct CreateNoteDto {
    @min_len(3)
    @max_len(120)
    title: string
    @not_empty
    content: string
}

validator CreateNoteValidator for CreateNoteDto {
    rule_for(title)
        .not_empty()
        .min_len(3)
        .max_len(120)
        .with_message("El título debe tener entre 3 y 120 caracteres")

    rule_for(content)
        .not_empty()
        .must(|c| not c.contains("spam"), "No se permite contenido spam")

    when(self.title.starts_with("[URGENTE]")) {
        rule_for(content).min_len(10)
    }
}
```

- El compilador valida semánticamente (`typecheck`) que `CreateNoteDto` exista y que cada campo en `rule_for(campo)` pertenezca al struct objetivo.
- Se genera automáticamente `pub struct CreateNoteValidator;` y la implementación `impl Validatable for CreateNoteDto` usando `FluentValidator`.

---

## 2. Acumulación de Errores (`422 Unprocessable Entity`)

A diferencia de la validación *fail-fast*, `FluentValidator` evalúa todas las reglas y devuelve todos los fallos encontrados en una sola respuesta JSON:

```json
{
  "codigo": "VALIDATION_ERROR",
  "mensaje": "Error de validación en los datos enviados",
  "detalles": {
    "errores": [
      {
        "campo": "email",
        "codigo": "INVALID_EMAIL",
        "mensaje": "Debe ingresar un correo electrónico válido"
      },
      {
        "campo": "password",
        "codigo": "MIN_LENGTH",
        "mensaje": "La contraseña debe tener al menos 8 caracteres"
      }
    ]
  }
}
```

---

## 3. Reglas Disponibles en `RuleBuilder`

| Categoría | Métodos |
| :--- | :--- |
| **Cadenas** | `.not_empty()`, `.not_blank()`, `.min_len(n)`, `.max_len(n)`, `.length_between(min, max)`, `.email()`, `.starts_with(p)`, `.ends_with(s)`, `.contains(sub)`, `.alphanumeric()`, `.digits_only()`, `.equal_to(val, msg)`, `.not_equal_to(val, msg)` |
| **Números** | `.greater_than(n)`, `.greater_than_or_equal(n)`, `.less_than(n)`, `.less_than_or_equal(n)`, `.inclusive_between(min, max)`, `.exclusive_between(min, max)` |
| **Colecciones** | `.not_empty()`, `.min_items(n)`, `.max_items(n)` |
| **Personalizadas y Flujo** | `.must(\|v\| ..., msg)`, `.when(cond)`, `.unless(cond)`, `.with_message(msg)`, `.with_code(code)` |
