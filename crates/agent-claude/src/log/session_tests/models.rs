use super::*;
use std::collections::BTreeSet;

#[test]
fn synthetic_message_keeps_model_but_shows_in_models_seen() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [
            assistant(
                at(10, 0, 0),
                "msg_1",
                Some("req_1"),
                OPUS,
                None,
                usage(0, 0),
            ),
            assistant(
                at(10, 0, 1),
                "msg_2",
                Some("req_1"),
                "<synthetic>",
                None,
                usage(0, 0),
            ),
        ],
    );
    assert_eq!(session.model(), Some(OPUS));
    let prices = PriceTable::embedded();
    assert_eq!(
        tally_with_floor(&session, &prices, at(0, 0, 0)).models_seen,
        BTreeSet::from([OPUS.to_string(), "<synthetic>".to_string()])
    );
}
