mod common;

use std::collections::BTreeSet;

use common::TestApp;
use proptest::{prelude::*, strategy::ValueTree, test_runner::TestRunner};
use serde_json::{Value, json};
use sqlx::PgPool;

#[derive(Clone, Debug)]
struct Rec {
    name: Option<&'static str>,
    count: Option<f64>,
    day: Option<&'static str>,
    done: bool,
    stage: Option<&'static str>,
}

struct Ids {
    name: String,
    count: String,
    day: String,
    done: String,
    stage: String,
}

// Stored values. "Z" is a select value with no matching choice, as psql could leave.
const NAMES: [Option<&str>; 8] = [
    None,
    Some(""),
    Some("a"),
    Some("A"),
    Some("ab"),
    Some("b%"),
    Some("_c"),
    Some("Ab_c"),
];
const COUNTS: [Option<f64>; 6] = [
    None,
    Some(-1.0),
    Some(0.0),
    Some(1.0),
    Some(2.5),
    Some(10.0),
];
const DAYS: [Option<&str>; 4] = [
    None,
    Some("2025-01-01"),
    Some("2025-01-02"),
    Some("2025-02-01"),
];
const STAGES: [Option<&str>; 5] = [None, Some("A"), Some("B"), Some("C"), Some("Z")];

// Values filters compare against.
const TEXTS: [&str; 7] = ["", "a", "A", "b", "%", "_", "ab"];
const NUMBERS: [f64; 4] = [-1.0, 0.0, 1.0, 2.5];
const DATES: [&str; 2] = ["2025-01-01", "2025-01-02"];
const CHOICES: [&str; 3] = ["A", "B", "Z"];

fn record() -> impl Strategy<Value = Rec> {
    (
        prop::sample::select(NAMES.to_vec()),
        prop::sample::select(COUNTS.to_vec()),
        prop::sample::select(DAYS.to_vec()),
        any::<bool>(),
        prop::sample::select(STAGES.to_vec()),
    )
        .prop_map(|(name, count, day, done, stage)| Rec {
            name,
            count,
            day,
            done,
            stage,
        })
}

fn cond(field: &str, op: &str, value: Value) -> Value {
    json!({ (field): { (op): value } })
}

fn leaf(ids: &Ids) -> BoxedStrategy<Value> {
    let (name, count, day, done, stage) = (
        ids.name.clone(),
        ids.count.clone(),
        ids.day.clone(),
        ids.done.clone(),
        ids.stage.clone(),
    );
    let empties = vec![name.clone(), count.clone(), day.clone(), stage.clone()];
    let stage_in = stage.clone();
    prop_oneof![
        (
            prop::sample::select(vec!["is", "isNot", "contains"]),
            prop::sample::select(TEXTS.to_vec())
        )
            .prop_map(move |(op, v)| cond(&name, op, json!(v))),
        (
            prop::sample::select(vec!["is", "gt", "gte", "lt", "lte"]),
            prop::sample::select(NUMBERS.to_vec())
        )
            .prop_map(move |(op, v)| cond(&count, op, json!(v))),
        (
            prop::sample::select(vec!["is", "before", "after"]),
            prop::sample::select(DATES.to_vec())
        )
            .prop_map(move |(op, v)| cond(&day, op, json!(v))),
        any::<bool>().prop_map(move |v| json!({ (done.clone()): v })),
        (
            prop::sample::select(vec!["is", "isNot"]),
            prop::sample::select(CHOICES.to_vec())
        )
            .prop_map(move |(op, v)| cond(&stage, op, json!(v))),
        prop::sample::subsequence(CHOICES.to_vec(), 0..=3).prop_map(move |v| cond(
            &stage_in,
            "in",
            json!(v)
        )),
        (prop::sample::select(empties), any::<bool>()).prop_map(|(f, v)| cond(
            &f,
            "empty",
            json!(v)
        )),
    ]
    .boxed()
}

fn filter(ids: &Ids) -> impl Strategy<Value = Value> {
    leaf(ids).prop_recursive(3, 24, 3, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..3).prop_map(|v| json!({ "and": v })),
            prop::collection::vec(inner, 0..3).prop_map(|v| json!({ "or": v })),
        ]
    })
}

fn eval(w: &Value, r: &Rec, ids: &Ids) -> bool {
    let (key, inner) = w.as_object().unwrap().iter().next().unwrap();
    match key.as_str() {
        "and" => inner.as_array().unwrap().iter().all(|w| eval(w, r, ids)),
        "or" => inner.as_array().unwrap().iter().any(|w| eval(w, r, ids)),
        field => {
            let (op, v) = match inner {
                Value::Object(o) => {
                    let (op, v) = o.iter().next().unwrap();
                    (op.as_str(), v)
                }
                v => ("is", v),
            };
            if field == ids.name {
                text(r.name, op, v)
            } else if field == ids.count {
                number(r.count, op, v)
            } else if field == ids.day {
                date(r.day, op, v)
            } else if field == ids.done {
                r.done == v.as_bool().unwrap()
            } else {
                select(r.stage, op, v)
            }
        }
    }
}

fn text(x: Option<&str>, op: &str, v: &Value) -> bool {
    let empty = x.is_none_or(str::is_empty);
    let lower = x.map(str::to_lowercase);
    match (op, v) {
        ("empty", Value::Bool(b)) => empty == *b,
        ("is", Value::String(s)) if s.is_empty() => empty,
        ("isNot", Value::String(s)) if s.is_empty() => !empty,
        ("is", Value::String(s)) => lower.as_deref() == Some(s.to_lowercase().as_str()),
        ("isNot", Value::String(s)) => lower.as_deref() != Some(s.to_lowercase().as_str()),
        ("contains", Value::String(s)) => {
            s.is_empty() || lower.is_some_and(|l| l.contains(&s.to_lowercase()))
        }
        _ => unreachable!("{op} {v}"),
    }
}

fn number(x: Option<f64>, op: &str, v: &Value) -> bool {
    if op == "empty" {
        return x.is_none() == v.as_bool().unwrap();
    }
    let (Some(x), Some(v)) = (x, v.as_f64()) else {
        return false;
    };
    match op {
        "is" => x == v,
        "gt" => x > v,
        "gte" => x >= v,
        "lt" => x < v,
        "lte" => x <= v,
        _ => unreachable!("{op}"),
    }
}

fn date(x: Option<&str>, op: &str, v: &Value) -> bool {
    if op == "empty" {
        return x.is_none() == v.as_bool().unwrap();
    }
    let (Some(x), Some(v)) = (x, v.as_str()) else {
        return false;
    };
    match op {
        "is" => x == v,
        "before" => x < v,
        "after" => x > v,
        _ => unreachable!("{op}"),
    }
}

fn select(x: Option<&str>, op: &str, v: &Value) -> bool {
    match op {
        "empty" => x.is_none() == v.as_bool().unwrap(),
        "is" => x == v.as_str(),
        "isNot" => x != v.as_str(),
        "in" => x.is_some_and(|x| v.as_array().unwrap().iter().any(|c| c.as_str() == Some(x))),
        _ => unreachable!("{op}"),
    }
}

fn lit(v: Option<&str>) -> String {
    v.map_or("NULL".into(), |s| format!("'{s}'"))
}

#[sqlx::test]
async fn filters_match_a_reference_evaluator(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let project = app.create_project(&admin, "Props").await;
    let schema = app
        .create_table(&admin, project["id"].as_str().unwrap(), "Things")
        .await;
    let table = schema["table"]["id"].as_str().unwrap().to_owned();
    let mut add = Vec::new();
    for body in [
        json!({ "name": "Count", "type": "number", "options": { "decimals": 1 } }),
        json!({ "name": "Day", "type": "date" }),
        json!({ "name": "Done", "type": "checkbox" }),
        json!({ "name": "Stage", "type": "singleSelect", "options": { "choices": [
            { "name": "A", "color": "blue" }, { "name": "B", "color": "green" }, { "name": "C", "color": "red" },
        ] } }),
    ] {
        add.push(
            app.add_field(&admin, &table, body).await["id"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
    }
    let ids = Ids {
        name: schema["fields"][0]["id"].as_str().unwrap().to_owned(),
        count: add[0].clone(),
        day: add[1].clone(),
        done: add[2].clone(),
        stage: add[3].clone(),
    };

    let mut runner = TestRunner::deterministic();
    let records = prop::collection::vec(record(), 80)
        .new_tree(&mut runner)
        .unwrap()
        .current();
    let rows: Vec<String> = records
        .iter()
        .enumerate()
        .map(|(i, r)| {
            format!(
                "('rec_{i}', {i}, {}, {}, {}, {}, {})",
                lit(r.name),
                r.count.map_or("NULL".into(), |c| c.to_string()),
                lit(r.day),
                r.done,
                lit(r.stage)
            )
        })
        .collect();
    let q = app.qualified(&table).await;
    app.sql(&format!(
        "INSERT INTO {q} (\"_id\", \"_order\", \"name\", \"count\", \"day\", \"done\", \"stage\") VALUES {}",
        rows.join(", ")
    ))
    .await;

    let strategy = filter(&ids);
    for _ in 0..300 {
        let w = strategy.new_tree(&mut runner).unwrap().current();
        let expected: BTreeSet<String> = records
            .iter()
            .enumerate()
            .filter(|(_, r)| eval(&w, r, &ids))
            .map(|(i, _)| format!("rec_{i}"))
            .collect();
        let got: BTreeSet<String> = app
            .ids(&admin, &table, json!({ "where": w, "limit": 500 }))
            .await
            .into_iter()
            .collect();
        assert_eq!(got, expected, "where: {w}");
    }
}
