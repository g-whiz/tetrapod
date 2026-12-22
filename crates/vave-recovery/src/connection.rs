/// Tells whether an answer that waits is still for the host that asked for it.
///
/// The USB driver numbers the connections to the host. The number can change
/// between two calls although a host is there both times.
///
/// # Examples
///
/// ```
/// use vave_recovery::Connection;
///
/// let mut connection = Connection::new();
/// assert!(!connection.continues(Some(1)));
/// assert!(connection.continues(Some(1)));
/// assert!(!connection.continues(Some(2)));
/// ```
#[derive(Debug, Default)]
pub struct Connection {
    session: Option<u32>,
}

impl Connection {
    /// Starts with no host.
    #[must_use]
    pub const fn new() -> Self {
        Self { session: None }
    }

    /// Returns whether `session` is a connection, and the one of the last call.
    pub fn continues(&mut self, session: Option<u32>) -> bool {
        let last = core::mem::replace(&mut self.session, session);
        session.is_some() && session == last
    }
}
