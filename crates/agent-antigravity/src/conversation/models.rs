use super::decode::Call;

pub fn resolve(calls: &[Call]) -> Vec<Option<String>> {
    calls.iter().map(|call| resolve_one(call, calls)).collect()
}

fn resolve_one(call: &Call, calls: &[Call]) -> Option<String> {
    call.model
        .clone()
        .or_else(|| borrowed_by_label(call, calls))
        .or_else(|| only_model(calls))
}

fn borrowed_by_label(call: &Call, calls: &[Call]) -> Option<String> {
    let label = call.label.as_deref()?;
    calls
        .iter()
        .rev()
        .filter(|other| other.label.as_deref() == Some(label))
        .find_map(|other| other.model.clone())
}

fn only_model(calls: &[Call]) -> Option<String> {
    let mut models = calls.iter().filter_map(|call| call.model.as_deref());
    let first = models.next()?;
    models.all(|model| model == first).then(|| first.to_owned())
}
