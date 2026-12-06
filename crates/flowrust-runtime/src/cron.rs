use chrono::{Datelike, DateTime, Timelike, Utc};
use std::future::Future;
use std::time::Duration;

fn field_matches(field: &str, value: u32) -> bool {
    for part in field.split(',') {
        let p = part.trim();
        if p == "*" {
            return true;
        }
        if let Some(step_str) = p.strip_prefix("*/") {
            if let Ok(step) = step_str.parse::<u32>()
                && step > 0
                && value % step == 0
            {
                return true;
            }
            continue;
        }
        if let Some((start_s, end_s)) = p.split_once('-') {
            if let (Ok(start), Ok(end)) = (start_s.parse::<u32>(), end_s.parse::<u32>())
                && value >= start
                && value <= end
            {
                return true;
            }
            continue;
        }
        if let Ok(exact) = p.parse::<u32>()
            && value == exact
        {
            return true;
        }
    }
    false
}

/// Evalúa si una expresión cron estándar de 5 campos (`min hora día mes día_semana`) coincide con `now`.
pub fn cron_matches(expr: &str, now: DateTime<Utc>) -> bool {
    let parts: Vec<&str> = expr.split_whitespace().collect();
    if parts.len() != 5 {
        return false;
    }
    let minute = now.minute();
    let hour = now.hour();
    let day = now.day();
    let month = now.month();
    let weekday = now.weekday().num_days_from_sunday();

    field_matches(parts[0], minute)
        && field_matches(parts[1], hour)
        && field_matches(parts[2], day)
        && field_matches(parts[3], month)
        && field_matches(parts[4], weekday)
}

/// Lanza una tarea `@cron` en segundo plano verificando cada 60 segundos si corresponde ejecutarla.
pub fn spawn_cron_task<F, Fut>(name: &'static str, expr: &'static str, mut job: F)
where
    F: FnMut() -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        // Descartar el primer tick inmediato para esperar al primer ciclo real, o evaluar en cada tick:
        interval.tick().await;
        loop {
            interval.tick().await;
            let now = Utc::now();
            if cron_matches(expr, now) {
                tracing::info!(cron_task = name, expr = expr, "Ejecutando tarea @cron");
                job().await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn cron_expression_matches_expected_times() {
        let dt = Utc.with_ymd_and_hms(2026, 12, 6, 14, 15, 0).unwrap();
        assert!(cron_matches("*/5 * * * *", dt));
        assert!(cron_matches("15 14 * * *", dt));
        assert!(cron_matches("10-20 14 6 12 *", dt));
        assert!(!cron_matches("*/10 * * * *", dt));
        assert!(!cron_matches("0 0 * * *", dt));
    }
}
