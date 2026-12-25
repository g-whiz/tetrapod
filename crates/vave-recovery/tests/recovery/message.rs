use vave_recovery::{KEEP_ALIVE_MESSAGE, STATUS_MESSAGE, TestCommand};

#[test]
fn only_the_message_of_a_test_command_is_one() {
    for command in TestCommand::ALL {
        let message = command.message();
        assert_eq!(TestCommand::from_message(message), Some(command));
        for index in [0, 1, 2, 3, 5] {
            let mut changed = message;
            changed[index] ^= 1;
            assert_eq!(TestCommand::from_message(changed), None);
        }
    }
    for message in [KEEP_ALIVE_MESSAGE, STATUS_MESSAGE] {
        assert_eq!(TestCommand::from_message(message), None);
    }
}
