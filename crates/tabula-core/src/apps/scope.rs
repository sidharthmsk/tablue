//! What an app request may touch. Narrowing a table's `Schema` to the
//! granted fields makes the existing query and write checks enforce grants:
//! an ungranted field is simply not there.

use crate::{
    error::{ApiError, ApiResult},
    query::Schema,
};

use super::{Access, GrantLevel};

#[derive(Clone, Debug)]
pub struct AppScope {
    pub grants: Access,
}

impl AppScope {
    pub fn narrow(&self, mut schema: Schema, need: GrantLevel) -> ApiResult<Schema> {
        let Some(grant) = self.grants.get(&schema.table.id) else {
            return Err(ApiError::app_forbidden(
                "This app has no access to that table",
            ));
        };
        if need == GrantLevel::Write && grant.level != GrantLevel::Write {
            return Err(ApiError::app_forbidden("This app can only read that table"));
        }
        schema
            .fields
            .retain(|f| f.primary || grant.fields.contains(&f.id));
        // Links into ungranted tables keep their IDs but lose their titles.
        for (table_id, target) in &mut schema.targets {
            if !self.grants.contains_key(table_id) {
                target.primary = None;
            }
        }
        Ok(schema)
    }
}
