use super::*;

fn query_plan(db: &Path, sql: &str, params: &[&dyn rusqlite::ToSql]) -> String {
    let connection = Connection::open(db).expect("the fixture opens for a plan");
    let mut statement = connection
        .prepare(&format!("explain query plan {sql}"))
        .expect("the query plan explains");
    let detail: Vec<String> = statement
        .query_map(params, |row| row.get::<_, String>(3))
        .expect("the plan reads")
        .map(Result::unwrap)
        .collect();
    detail.join(" | ")
}

#[test]
fn the_week_answer_query_uses_the_time_created_index() {
    let dir = TempDir::new("plan-week");
    let db = dir.db("opencode");
    let writer = create_fixture_db(&db, false);
    drop(writer);

    let plan = query_plan(&db, WEEK_ANSWERS, &[&0_i64]);
    eprintln!("k5c week answers plan: {plan}");
    assert!(
        plan.contains("USING INDEX session_message_time_created_idx"),
        "the week answers query does not use the time_created index: {plan}"
    );
}

#[test]
fn the_incremental_answer_query_uses_the_time_created_index() {
    let dir = TempDir::new("plan-new");
    let db = dir.db("opencode");
    let writer = create_fixture_db(&db, false);
    drop(writer);

    let plan = query_plan(&db, ANSWERS_AFTER, &[&0_i64, &0_i64]);
    eprintln!("k5a incremental answers plan: {plan}");
    assert!(
        plan.contains("USING INDEX session_message_time_created_idx"),
        "the incremental answers query does not use the time_created index: {plan}"
    );
}
