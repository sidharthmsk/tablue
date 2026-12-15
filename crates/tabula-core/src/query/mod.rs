//! Reading records: the filter compiler and the record, group and total
//! queries. The user table is always aliased `t` in the SQL built here.

pub mod aggregate;
pub mod builtin;
pub mod columns;
pub mod export;
pub mod filter;
pub mod groups;
pub mod records;
pub mod scope;
pub mod sql;

use std::collections::HashMap;

use sqlx::PgConnection;

use crate::{
    ddl::{self, TableMeta},
    error::{ApiError, ApiResult},
    meta::{self, Field, FieldType},
};

/// A table that link fields point at, and the field its titles come from.
#[derive(Clone, Debug)]
pub struct Target {
    pub table: TableMeta,
    /// None when the target's primary field is broken.
    pub primary: Option<Field>,
}

/// Everything the compiler needs to know about one table.
#[derive(Clone, Debug)]
pub struct Schema {
    pub table: TableMeta,
    /// The fields this caller may read and write.
    pub fields: Vec<Field>,
    /// Every field a new record starts with a value from, including fields an
    /// app's grant hides: an app may not set them, but the default still applies.
    pub defaults: Vec<Field>,
    /// Link targets, by table ID.
    pub targets: HashMap<String, Target>,
}

impl Schema {
    pub async fn load(conn: &mut PgConnection, table_id: &str) -> ApiResult<Schema> {
        let table = ddl::table_meta(conn, table_id).await?;
        let fields = meta::fields_of(&mut *conn, table_id).await?;
        let defaults = fields
            .iter()
            .filter(|f| !f.broken && f.options.default_value.is_some())
            .cloned()
            .collect();
        let mut targets = HashMap::new();
        for f in &fields {
            let Some(id) = f.options.link_table_id.as_deref() else {
                continue;
            };
            if f.field_type != FieldType::Link || targets.contains_key(id) {
                continue;
            }
            let target = if id == table.id {
                table.clone()
            } else {
                ddl::table_meta(conn, id).await?
            };
            let primary = meta::fields_of(&mut *conn, id)
                .await?
                .into_iter()
                .find(|p| p.primary && !p.broken);
            targets.insert(
                id.to_owned(),
                Target {
                    table: target,
                    primary,
                },
            );
        }
        Ok(Schema {
            table,
            fields,
            defaults,
            targets,
        })
    }

    pub fn field(&self, id: &str) -> Option<&Field> {
        self.fields.iter().find(|f| f.id == id)
    }

    pub fn resolve(&self, id: &str, path: &str) -> ApiResult<&Field> {
        resolve(&self.fields, id, path)
    }

    pub fn target(&self, f: &Field) -> Option<&Target> {
        f.options
            .link_table_id
            .as_ref()
            .and_then(|id| self.targets.get(id))
    }
}

/// The field `id` names, reporting errors at `path`. It must have a column.
pub fn resolve<'a>(fields: &'a [Field], id: &str, path: &str) -> ApiResult<&'a Field> {
    let f = fields
        .iter()
        .find(|f| f.id == id)
        .ok_or_else(|| ApiError::field_not_found().at(path))?;
    if f.broken {
        return Err(ApiError::invalid_query(
            path,
            format!("{}'s column is missing from Postgres", f.name),
        ));
    }
    Ok(f)
}

pub fn count_u32(n: i64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// An Invoices table in `studio_ops` with one field of most types, linking
/// to Clients. Unit tests compile SQL against it.
#[cfg(test)]
pub mod testing {
    use std::collections::HashMap;

    use super::{Schema, Target};
    use crate::{
        color::TagColor,
        ddl::TableMeta,
        meta::{Choice, Field, FieldOptions, FieldType},
    };

    fn table(id: &str, name: &str, db_name: &str) -> TableMeta {
        TableMeta {
            id: id.into(),
            project_id: "prj_1".into(),
            name: name.into(),
            db_name: db_name.into(),
            schema: "studio_ops".into(),
        }
    }

    fn field(id: &str, name: &str, db_name: &str, t: FieldType, options: FieldOptions) -> Field {
        Field {
            id: id.into(),
            table_id: "tbl_inv".into(),
            name: name.into(),
            db_name: db_name.into(),
            field_type: t,
            options,
            primary: id == "fld_name",
            order: 0.0,
            broken: false,
        }
    }

    pub fn schema() -> Schema {
        let choices = ["Draft", "Sent", "Paid"]
            .map(|n| Choice {
                id: Some(format!("cho_{n}")),
                name: n.into(),
                color: TagColor::Blue,
            })
            .to_vec();
        let link = |single: bool| FieldOptions {
            link_table_id: Some("tbl_cli".into()),
            single: Some(single),
            ..Default::default()
        };
        let none = FieldOptions::default;
        let fields = vec![
            field("fld_name", "Name", "name", FieldType::Text, none()),
            field("fld_notes", "Notes", "notes", FieldType::LongText, none()),
            field("fld_amt", "Amount", "amount", FieldType::Currency, none()),
            field(
                "fld_stat",
                "Status",
                "status",
                FieldType::SingleSelect,
                FieldOptions {
                    choices: Some(choices),
                    ..Default::default()
                },
            ),
            field("fld_iss", "Issued", "issued", FieldType::Date, none()),
            field("fld_done", "Done", "done", FieldType::Checkbox, none()),
            field("fld_own", "Owner", "owner", FieldType::User, none()),
            field("fld_cli", "Client", "client", FieldType::Link, link(true)),
            field(
                "fld_con",
                "Contacts",
                "invoices__contacts",
                FieldType::Link,
                link(false),
            ),
            field(
                "fld_tags",
                "Tags",
                "tags",
                FieldType::MultiSelect,
                FieldOptions {
                    choices: Some(
                        ["Urgent", "Travel", "Software"]
                            .map(|n| Choice {
                                id: Some(format!("cho_{n}")),
                                name: n.into(),
                                color: TagColor::Red,
                            })
                            .to_vec(),
                    ),
                    ..Default::default()
                },
            ),
        ];
        let mut client_name = field("fld_cname", "Name", "name", FieldType::Text, none());
        client_name.table_id = "tbl_cli".into();
        client_name.primary = true;
        Schema {
            table: table("tbl_inv", "Invoices", "invoices"),
            defaults: fields
                .iter()
                .filter(|f| f.options.default_value.is_some())
                .cloned()
                .collect(),
            fields,
            targets: HashMap::from([(
                "tbl_cli".to_owned(),
                Target {
                    table: table("tbl_cli", "Clients", "clients"),
                    primary: Some(client_name),
                },
            )]),
        }
    }
}
