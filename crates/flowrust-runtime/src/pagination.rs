use sea_orm::{DatabaseConnection, EntityTrait, PaginatorTrait, SelectorTrait};
use serde::{Deserialize, Serialize};

use crate::error::ApiError;

/// Parámetros de paginación estándar para endpoints `GET` con `Query[PageQuery]`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageQuery {
    pub page: Option<u64>,
    pub per_page: Option<u64>,
}

impl PageQuery {
    pub fn page_num(&self) -> u64 {
        self.page.unwrap_or(1).max(1)
    }

    pub fn limit(&self) -> u64 {
        self.per_page.unwrap_or(20).clamp(1, 200)
    }

    pub fn offset(&self) -> u64 {
        (self.page_num() - 1) * self.limit()
    }
}

/// Respuesta paginada tipada `Page[T]`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: u64,
    pub page: u64,
    pub per_page: u64,
    pub total_pages: u64,
}

impl<T> Page<T> {
    pub fn new(items: Vec<T>, total: u64, page: u64, per_page: u64) -> Self {
        let safe_per_page = per_page.max(1);
        let total_pages = if total == 0 {
            0
        } else {
            total.div_ceil(safe_per_page)
        };
        Self {
            items,
            total,
            page: page.max(1),
            per_page: safe_per_page,
            total_pages,
        }
    }

    /// Transforma los elementos de la página preservando metadatos de paginación.
    pub fn map<U, F>(self, f: F) -> Page<U>
    where
        F: FnMut(T) -> U,
    {
        Page {
            items: self.items.into_iter().map(f).collect(),
            total: self.total,
            page: self.page,
            per_page: self.per_page,
            total_pages: self.total_pages,
        }
    }
}

/// Ejecuta paginación sobre un `sea_orm::Select<E>` usando `PaginatorTrait`.
pub async fn paginate_select<E>(
    select: sea_orm::Select<E>,
    db: &DatabaseConnection,
    query: &PageQuery,
) -> Result<Page<E::Model>, ApiError>
where
    E: EntityTrait,
    E::Model: Sync,
    sea_orm::SelectModel<E::Model>: SelectorTrait<Item = E::Model>,
{
    let page = query.page_num();
    let per_page = query.limit();
    let paginator = select.paginate(db, per_page);
    let total = paginator.num_items().await?;
    let items = paginator.fetch_page(page - 1).await?;
    Ok(Page::new(items, total, page, per_page))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_calculates_total_pages_and_clamps_bounds() {
        let q = PageQuery {
            page: Some(0),
            per_page: Some(500),
        };
        assert_eq!(q.page_num(), 1);
        assert_eq!(q.limit(), 200);
        assert_eq!(q.offset(), 0);

        let p = Page::new(vec!["a", "b"], 25, 2, 10);
        assert_eq!(p.total_pages, 3);
        assert_eq!(p.page, 2);
    }
}
