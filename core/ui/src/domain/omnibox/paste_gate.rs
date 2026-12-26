//! [`PasteGate`] — which of the pastes asked for may still land (#498).

/// Names one request for the clipboard, so that its late answer is recognised.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PasteTicket(u64);

/// Tickets issued since the user last touched the address bar.
///
/// Reading the clipboard waits for another program, so the text can arrive after
/// the user has moved on. Closing the gate turns every answer still on its way
/// into nothing; pastes asked for one after another all land.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PasteGate {
    issued: u64,
    closed_below: u64,
}

impl PasteGate {
    /// A ticket for a paste asked for now.
    pub const fn issue(&mut self) -> PasteTicket {
        let ticket = PasteTicket(self.issued);
        self.issued = self.issued.saturating_add(1);
        ticket
    }

    /// Refuses every ticket issued so far.
    pub const fn close(&mut self) {
        self.closed_below = self.issued;
    }

    /// Whether the answer to `ticket` may still be applied.
    #[must_use]
    pub const fn admits(&self, ticket: PasteTicket) -> bool {
        ticket.0 >= self.closed_below && ticket.0 < self.issued
    }
}
