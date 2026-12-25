use vave_recovery::{
    APP_ANSWER, APP_ANSWER_CONTENT, APP_COMMANDS, DOWNLOAD_MESSAGE, KEEP_ALIVE_ANSWER,
    KEEP_ALIVE_MESSAGE, MESSAGE_HEADER, STATUS_ANSWER, STATUS_MESSAGE, SysExReader, TestCommand,
    app_answer, app_command,
};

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

#[test]
fn no_other_message_is_a_command_of_the_instrument() {
    let [start, manufacturer, v, b] = MESSAGE_HEADER;
    for command in 0..=0x7f {
        let message = [start, manufacturer, v, b, command, 0xf7];
        let expected = APP_COMMANDS.contains(&command).then_some(command);
        assert_eq!(app_command(message), expected);
        for index in [0, 1, 2, 3, 5] {
            let mut changed = message;
            changed[index] ^= 1;
            assert_eq!(app_command(changed), None);
        }
    }
    let others = TestCommand::ALL.map(TestCommand::message);
    for message in others
        .into_iter()
        .chain([KEEP_ALIVE_MESSAGE, STATUS_MESSAGE, DOWNLOAD_MESSAGE])
    {
        assert_eq!(app_command(message), None);
    }
}

#[test]
fn an_answer_of_the_instrument_is_one_message_whatever_it_holds() {
    assert!(![KEEP_ALIVE_ANSWER, STATUS_ANSWER].contains(&APP_ANSWER));
    for byte in 0..=u8::MAX {
        let answer = app_answer([byte; APP_ANSWER_CONTENT]);
        assert_eq!(answer[..4], MESSAGE_HEADER);
        assert_eq!((answer[4], answer[23]), (APP_ANSWER, 0xf7));
        assert!(answer[5..23].iter().all(|found| *found == byte & 0x7f));
        let mut reader = SysExReader::new();
        assert!(answer.iter().all(|byte| reader.push(*byte).is_none()));
    }
}
