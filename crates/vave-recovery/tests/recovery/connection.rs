use vave_recovery::Connection;

#[test]
fn a_connection_continues_only_while_its_number_stays_the_same() {
    let mut connection = Connection::new();
    let steps = [
        (None, false),
        (Some(1), false),
        (Some(1), true),
        (Some(2), false),
        (Some(2), true),
        (None, false),
        (None, false),
        (Some(2), false),
        (Some(2), true),
    ];
    for (step, (session, continues)) in steps.into_iter().enumerate() {
        assert_eq!(connection.continues(session), continues, "step {step}");
    }
}
