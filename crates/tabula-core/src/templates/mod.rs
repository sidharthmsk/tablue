//! Built-in app templates (#138): a table or two plus an app that reads them.
//! The sources are compiled in, so a template travels with the server.

use serde::Serialize;
use ts_rs::TS;

use crate::{color::TagColor, meta::FieldType};

pub mod install;

pub struct Template {
    /// The key in `POST /projects/:id/templates/:key`.
    pub key: &'static str,
    /// The app's name.
    pub name: &'static str,
    pub description: &'static str,
    /// The app's icon. Apps draw an emoji, not a glyph.
    pub emoji: &'static str,
    pub source: &'static str,
    pub tables: &'static [TemplateTable],
}

pub struct TemplateTable {
    pub name: &'static str,
    /// The table's 3×3 glyph icon.
    pub glyph: &'static str,
    pub fields: &'static [TemplateField],
}

pub struct TemplateField {
    pub name: &'static str,
    pub kind: FieldKind,
}

pub enum FieldKind {
    Checkbox,
    Date,
    LongText,
    SingleSelect(&'static [(&'static str, TagColor)]),
    /// Tags: a row may have several of the options.
    MultiSelect(&'static [(&'static str, TagColor)]),
    /// Another table in the same template, by its name.
    Link(&'static str),
}

const TASKS: Template = Template {
    key: "todo",
    name: "Tasks",
    description: "Today, Now and Later lists with a triage queue.",
    emoji: "✅",
    source: include_str!("../../../../templates/todo.tsx"),
    tables: &[TemplateTable {
        name: "Tasks",
        glyph: "011011011",
        fields: &[
            TemplateField {
                name: "List",
                kind: FieldKind::SingleSelect(&[
                    ("Now", TagColor::Green),
                    ("Today", TagColor::Yellow),
                    ("Later", TagColor::Purple),
                ]),
            },
            TemplateField {
                name: "Done",
                kind: FieldKind::Checkbox,
            },
            TemplateField {
                name: "Due",
                kind: FieldKind::Date,
            },
        ],
    }],
};

const NOTES: Template = Template {
    key: "notes",
    name: "Notes",
    description: "A list of notes, each one a page with a rich-text body.",
    emoji: "📝",
    source: include_str!("../../../../templates/notes.tsx"),
    tables: &[TemplateTable {
        name: "Notes",
        glyph: "110101111",
        fields: &[
            TemplateField {
                name: "Body",
                kind: FieldKind::LongText,
            },
            TemplateField {
                name: "Folder",
                kind: FieldKind::SingleSelect(&[
                    ("Inbox", TagColor::Gray),
                    ("Work", TagColor::Blue),
                    ("Personal", TagColor::Green),
                ]),
            },
        ],
    }],
};

const HABITS: Template = Template {
    key: "habits",
    name: "Habits",
    description: "Habits with their weekly streaks and a year heatmap.",
    emoji: "🌱",
    source: include_str!("../../../../templates/habits.tsx"),
    tables: &[
        TemplateTable {
            name: "Habits",
            glyph: "111000111",
            fields: &[
                TemplateField {
                    name: "Group",
                    kind: FieldKind::SingleSelect(&[
                        ("Health", TagColor::Green),
                        ("Mind", TagColor::Blue),
                        ("Work", TagColor::Orange),
                    ]),
                },
                TemplateField {
                    name: "Priority",
                    kind: FieldKind::SingleSelect(&[
                        ("High", TagColor::Red),
                        ("Medium", TagColor::Yellow),
                        ("Low", TagColor::Gray),
                    ]),
                },
            ],
        },
        TemplateTable {
            name: "Check-ins",
            glyph: "010111010",
            fields: &[
                TemplateField {
                    name: "Habit",
                    kind: FieldKind::Link("Habits"),
                },
                TemplateField {
                    name: "Day",
                    kind: FieldKind::Date,
                },
            ],
        },
    ],
};

pub const TEMPLATES: [Template; 3] = [TASKS, NOTES, HABITS];

pub fn find(key: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.key == key)
}

/// What the gallery shows: everything but the source.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TemplateSummary {
    pub key: String,
    pub name: String,
    pub description: String,
    pub emoji: String,
    pub tables: Vec<TemplateTableSummary>,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TemplateTableSummary {
    pub name: String,
    pub glyph: String,
    pub fields: Vec<TemplateFieldSummary>,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TemplateFieldSummary {
    pub name: String,
    #[serde(rename = "type")]
    pub field_type: FieldType,
    /// A select's choices, by name; left out for every other type.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub choices: Option<Vec<String>>,
}

pub fn summaries() -> Vec<TemplateSummary> {
    TEMPLATES.iter().map(summary).collect()
}

fn summary(template: &Template) -> TemplateSummary {
    TemplateSummary {
        key: template.key.to_owned(),
        name: template.name.to_owned(),
        description: template.description.to_owned(),
        emoji: template.emoji.to_owned(),
        tables: template
            .tables
            .iter()
            .map(|table| TemplateTableSummary {
                name: table.name.to_owned(),
                glyph: table.glyph.to_owned(),
                fields: table
                    .fields
                    .iter()
                    .map(|f| {
                        let (field_type, choices) = match f.kind {
                            FieldKind::Checkbox => (FieldType::Checkbox, None),
                            FieldKind::Date => (FieldType::Date, None),
                            FieldKind::LongText => (FieldType::LongText, None),
                            FieldKind::SingleSelect(names) => (
                                FieldType::SingleSelect,
                                Some(names.iter().map(|(n, _)| (*n).to_owned()).collect()),
                            ),
                            FieldKind::MultiSelect(names) => (
                                FieldType::MultiSelect,
                                Some(names.iter().map(|(n, _)| (*n).to_owned()).collect()),
                            ),
                            FieldKind::Link(_) => (FieldType::Link, None),
                        };
                        TemplateFieldSummary {
                            name: f.name.to_owned(),
                            field_type,
                            choices,
                        }
                    })
                    .collect(),
            })
            .collect(),
    }
}
