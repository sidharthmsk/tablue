//! The icon a project, table, view or app shows next to its name: a 3×3
//! glyph for projects, tables and views, an emoji or built-in icon for apps.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;

use crate::error::{ApiError, ApiResult};

/// An item's icon, stored as this JSON in a nullable `icon` jsonb column:
/// `{"kind":"glyph","bits":"111010010"}` for projects, tables and views, and
/// `{"kind":"emoji","value":"💰"}` or `{"kind":"icon","name":"star"}` for apps.
/// `name` is a key of the web app's icon set; one the app doesn't know shows
/// the default icon. No icon (null) shows the default icon too. A glyph's
/// `bits` are nine cells, row by row: 0 dim, 1 lit, 2 accent, one at least lit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum ItemIcon {
    Emoji { value: String },
    Icon { name: String },
    Glyph { bits: String },
}

impl ItemIcon {
    /// Trims and checks it: one emoji (sequences like flags and families
    /// count as one), or an icon name of letters and digits.
    pub fn validated(self, path: &str) -> ApiResult<Self> {
        match self {
            Self::Emoji { value } => {
                let value = value.trim().to_owned();
                let ok = !value.is_empty()
                    && value.len() <= 64
                    && value.chars().count() <= 16
                    // Keycaps like 1️⃣ start with an ASCII digit, # or *; nothing else ASCII belongs.
                    && value.chars().all(|c| {
                        !c.is_control()
                            && !c.is_whitespace()
                            && (!c.is_ascii() || c.is_ascii_digit() || c == '#' || c == '*')
                    })
                    && !value.is_ascii();
                if !ok {
                    return Err(ApiError::invalid_value(
                        path,
                        "An emoji icon must be a single emoji",
                    ));
                }
                Ok(Self::Emoji { value })
            }
            Self::Icon { name } => {
                let ok = !name.is_empty()
                    && name.len() <= 32
                    && name.starts_with(|c: char| c.is_ascii_alphabetic())
                    && name.chars().all(|c| c.is_ascii_alphanumeric());
                if !ok {
                    return Err(ApiError::invalid_value(
                        path,
                        "An icon name is letters and digits, like \"star\"",
                    ));
                }
                Ok(Self::Icon { name })
            }
            Self::Glyph { bits } => {
                let bits: String = bits
                    .chars()
                    .filter(|c| *c != '/' && !c.is_whitespace())
                    .collect();
                let ok = bits.len() == 9
                    && bits.chars().all(|c| matches!(c, '0' | '1' | '2'))
                    && bits.contains(['1', '2']);
                if !ok {
                    return Err(ApiError::invalid_value(
                        path,
                        "A glyph is nine cells of 0, 1 or 2",
                    ));
                }
                Ok(Self::Glyph { bits })
            }
        }
    }

    /// Apps draw emoji and named icons, not glyphs.
    pub fn not_glyph(self, path: &str) -> ApiResult<Self> {
        match self {
            Self::Glyph { .. } => Err(ApiError::invalid_value(
                path,
                "Apps take an emoji or a built-in icon",
            )),
            _ => Ok(self),
        }
    }

    /// Projects, tables and views draw only glyphs; apps keep emoji and named icons.
    pub fn only_glyph(self, path: &str) -> ApiResult<Self> {
        match self {
            Self::Glyph { .. } => Ok(self),
            _ => Err(ApiError::invalid_value(
                path,
                "Projects, tables and views take a 3×3 glyph icon",
            )),
        }
    }
}

/// An update request's `icon`: left out keeps it (`Keep`, with
/// `#[serde(default)]`), `null` removes it, and a value replaces it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum IconPatch {
    #[default]
    Keep,
    Set(Option<ItemIcon>),
}

impl<'de> Deserialize<'de> for IconPatch {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Option::<ItemIcon>::deserialize(d).map(Self::Set)
    }
}

impl IconPatch {
    /// The icon to write, checked, or `None` to leave it as it is.
    pub fn validated(self) -> ApiResult<Option<Option<ItemIcon>>> {
        Ok(match self {
            Self::Keep => None,
            Self::Set(Some(icon)) => Some(Some(icon.validated("icon")?)),
            Self::Set(None) => Some(None),
        })
    }

    /// As `validated`, for a project, table or view: a glyph or nothing.
    pub fn validated_glyph(self) -> ApiResult<Option<Option<ItemIcon>>> {
        Ok(match self.validated()? {
            Some(Some(icon)) => Some(Some(icon.only_glyph("icon")?)),
            other => other,
        })
    }

    /// As `validated`, for an app: an emoji, a named icon or nothing.
    pub fn validated_app(self) -> ApiResult<Option<Option<ItemIcon>>> {
        Ok(match self.validated()? {
            Some(Some(icon)) => Some(Some(icon.not_glyph("icon")?)),
            other => other,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emoji(v: &str) -> ApiResult<ItemIcon> {
        ItemIcon::Emoji { value: v.into() }.validated("icon")
    }
    fn icon(n: &str) -> ApiResult<ItemIcon> {
        ItemIcon::Icon { name: n.into() }.validated("icon")
    }

    #[test]
    fn wire_format() {
        let e: ItemIcon = serde_json::from_str(r#"{"kind":"emoji","value":"💰"}"#).unwrap();
        assert_eq!(
            e,
            ItemIcon::Emoji {
                value: "💰".into()
            }
        );
        let i: ItemIcon = serde_json::from_str(r#"{"kind":"icon","name":"star"}"#).unwrap();
        assert_eq!(
            serde_json::to_string(&i).unwrap(),
            r#"{"kind":"icon","name":"star"}"#
        );
        assert!(serde_json::from_str::<ItemIcon>(r#"{"kind":"image","url":"x"}"#).is_err());
    }

    #[test]
    fn emoji_rules() {
        for ok in ["💰", " 📚 ", "🇮🇳", "👨‍👩‍👧‍👦", "1️⃣", "❤️", "👍🏽"]
        {
            assert!(emoji(ok).is_ok(), "{ok}");
        }
        assert_eq!(
            emoji(" 📚 ").unwrap(),
            ItemIcon::Emoji {
                value: "📚".into()
            }
        );
        for bad in [
            "",
            "  ",
            "ab",
            "1",
            "💰 💰",
            "<b>",
            "💰\n💰",
            "\u{7}💰",
            &"💰".repeat(17),
        ] {
            assert!(emoji(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn icon_rules() {
        assert!(icon("star").is_ok());
        assert!(icon("typeNumber").is_ok());
        for bad in ["", "9lives", "star-2", "a b", "<svg>", &"a".repeat(33)] {
            assert!(icon(bad).is_err(), "{bad:?}");
        }
    }

    fn glyph(b: &str) -> ApiResult<ItemIcon> {
        ItemIcon::Glyph { bits: b.into() }.validated("icon")
    }

    #[test]
    fn glyph_wire_format() {
        let g: ItemIcon = serde_json::from_str(r#"{"kind":"glyph","bits":"111010010"}"#).unwrap();
        assert_eq!(
            serde_json::to_string(&g).unwrap(),
            r#"{"kind":"glyph","bits":"111010010"}"#
        );
    }

    #[test]
    fn glyph_rules() {
        for ok in ["111/010/010", " 111 010 010 ", "111010010"] {
            assert_eq!(
                glyph(ok).unwrap(),
                ItemIcon::Glyph {
                    bits: "111010010".into()
                },
                "{ok:?}"
            );
        }
        assert!(glyph("000000002").is_ok());
        for bad in ["", "000000000", "1110100101", "111/010/013", "abcdefghi"] {
            let err = glyph(bad).unwrap_err();
            assert!(
                format!("{err:?}").contains("A glyph is nine cells of 0, 1 or 2"),
                "{bad:?}: {err:?}"
            );
        }
    }

    #[test]
    fn only_glyph_for_projects_tables_and_views() {
        let g = ItemIcon::Glyph {
            bits: "111010010".into(),
        };
        assert_eq!(g.clone().only_glyph("icon").unwrap(), g);
        assert!(emoji("💰").unwrap().only_glyph("icon").is_err());
        assert!(icon("star").unwrap().only_glyph("icon").is_err());
        let p: IconPatch = IconPatch::Set(Some(emoji("💰").unwrap()));
        assert!(p.validated_glyph().is_err());
        assert_eq!(IconPatch::Set(None).validated_glyph().unwrap(), Some(None));
        assert!(g.clone().not_glyph("icon").is_err());
        assert!(IconPatch::Set(Some(g)).validated_app().is_err());
    }

    #[test]
    fn patch_tells_missing_from_null() {
        #[derive(Deserialize)]
        struct P {
            #[serde(default)]
            icon: IconPatch,
        }
        let p = |s: &str| serde_json::from_str::<P>(s).unwrap().icon;
        assert_eq!(p("{}"), IconPatch::Keep);
        assert_eq!(p(r#"{"icon":null}"#), IconPatch::Set(None));
        assert_eq!(
            p(r#"{"icon":{"kind":"icon","name":"app"}}"#),
            IconPatch::Set(Some(ItemIcon::Icon { name: "app".into() }))
        );
        assert_eq!(p("{}").validated().unwrap(), None);
        assert_eq!(p(r#"{"icon":null}"#).validated().unwrap(), Some(None));
        assert!(
            p(r#"{"icon":{"kind":"emoji","value":"abc"}}"#)
                .validated()
                .is_err()
        );
    }
}
