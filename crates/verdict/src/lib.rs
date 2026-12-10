//! Turns local and outside measurements into a green or red verdict (M4).

/// What BAIL tells the user after a test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// "Connection seems fine".
    Fine,
    /// "Problem detected", with the likely cause.
    Problem(Cause),
}

/// The likely cause shown under a red verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// Wi-Fi, router or cable: the default gateway is slow or loses packets.
    LocalNetwork,
    /// The user's own line.
    Connection,
    /// The ISP's route to this server: neighbours on the same ISP see it too.
    IspRoute,
    /// The server or service itself: everyone sees it.
    Server,
}

impl Verdict {
    /// The headline shown on the result card.
    pub fn headline(self) -> &'static str {
        match self {
            Verdict::Fine => "Connection seems fine",
            Verdict::Problem(_) => "Problem detected",
        }
    }
}

impl Cause {
    /// The one-line likely cause shown under the headline.
    pub fn label(self) -> &'static str {
        match self {
            Cause::LocalNetwork => "Your local network (Wi-Fi, router or cable)",
            Cause::Connection => "Your connection",
            Cause::IspRoute => "Your ISP's route to this server",
            Cause::Server => "The server or service itself",
        }
    }
}
