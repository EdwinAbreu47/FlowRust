use crate::error::ApiError;

/// Extension methods for `Option<T>` to make null/missing handling concise and expressive.
pub trait OptionExt<T> {
    /// Returns `Ok(val)` if `Some(val)`, or `Err(ApiError::not_found(msg))` if `None`.
    fn or_not_found(self, msg: impl Into<String>) -> Result<T, ApiError>;

    /// Returns `Ok(val)` if `Some(val)`, or `Err(ApiError::unauthorized(msg))` if `None`.
    fn or_unauthorized(self, msg: impl Into<String>) -> Result<T, ApiError>;

    /// Returns `Ok(val)` if `Some(val)`, or `Err(ApiError::bad_request(msg))` if `None`.
    fn or_bad_request(self, msg: impl Into<String>) -> Result<T, ApiError>;

    /// Returns `Ok(val)` if `Some(val)`, or `Err(ApiError::forbidden(msg))` if `None`.
    fn or_forbidden(self, msg: impl Into<String>) -> Result<T, ApiError>;

    /// Returns `Ok(val)` if `Some(val)`, or `Err(ApiError::conflict(msg))` if `None`.
    fn or_conflict(self, msg: impl Into<String>) -> Result<T, ApiError>;
}

impl<T> OptionExt<T> for Option<T> {
    fn or_not_found(self, msg: impl Into<String>) -> Result<T, ApiError> {
        self.ok_or_else(|| ApiError::not_found(msg))
    }

    fn or_unauthorized(self, msg: impl Into<String>) -> Result<T, ApiError> {
        self.ok_or_else(|| ApiError::unauthorized(msg))
    }

    fn or_bad_request(self, msg: impl Into<String>) -> Result<T, ApiError> {
        self.ok_or_else(|| ApiError::bad_request(msg))
    }

    fn or_forbidden(self, msg: impl Into<String>) -> Result<T, ApiError> {
        self.ok_or_else(|| ApiError::forbidden(msg))
    }

    fn or_conflict(self, msg: impl Into<String>) -> Result<T, ApiError> {
        self.ok_or_else(|| ApiError::conflict(msg))
    }
}

/// Extension methods for `Vec<T>` inspired by .NET LINQ for concise collection transformations.
pub trait VecExt<T> {
    /// Maps each element to a new value and collects into a `Vec<U>` (LINQ-style `.select(...)`).
    fn select<U, F>(self, f: F) -> Vec<U>
    where
        F: FnMut(T) -> U;

    /// Filters elements keeping only those matching the predicate (LINQ-style `.where_items(...)`).
    fn where_items<F>(self, predicate: F) -> Vec<T>
    where
        F: FnMut(&T) -> bool;
}

impl<T> VecExt<T> for Vec<T> {
    fn select<U, F>(self, f: F) -> Vec<U>
    where
        F: FnMut(T) -> U,
    {
        self.into_iter().map(f).collect()
    }

    fn where_items<F>(self, predicate: F) -> Vec<T>
    where
        F: FnMut(&T) -> bool,
    {
        self.into_iter().filter(predicate).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn option_ext_returns_expected_errors() {
        let none: Option<i64> = None;
        assert!(matches!(none.or_not_found("missing"), Err(ApiError::NotFound { .. })));

        let none: Option<i64> = None;
        assert!(matches!(none.or_unauthorized("denied"), Err(ApiError::Unauthorized { .. })));

        let some = Some(42);
        assert_eq!(some.or_not_found("missing").unwrap(), 42);
    }

    #[test]
    fn vec_ext_select_and_where_items() {
        let nums = vec![1, 2, 3, 4];
        let evens_doubled = nums.where_items(|n| n % 2 == 0).select(|n| n * 10);
        assert_eq!(evens_doubled, vec![20, 40]);
    }
}
