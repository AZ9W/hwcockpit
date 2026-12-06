// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pipe, in the shape the protocol client expects.
//!
//! Two crates meet here and neither may know the other: the transport lives in
//! `hwcockpit-platform`, the protocol in `hwcockpit-ipc` (ADR-0012). The join is
//! a type of this crate's own, which is also the only place allowed to make it.

use std::time::Duration;

use hwcockpit_ipc::{Client, ClientError, HelloResult, Transport};
use hwcockpit_ipc::{ClientInfo, ClientKind};
use hwcockpit_platform::pipe::{PipeConnection, connect};

/// The pipe the service listens on (`docs/02-architecture/ipc.md`).
const PIPE_NAME: &str = hwcockpit_ipc::PIPE_NAME;

/// How long to wait for any one answer.
///
/// Generous for a service that answers from a published board without touching
/// hardware, and short enough that a command against a service which has
/// stopped answering ends rather than hangs.
pub(crate) const ANSWER_WITHIN: Duration = Duration::from_secs(5);

/// A connection to the service, seen as a byte channel.
pub(crate) struct Pipe(PipeConnection);

impl Transport for Pipe {
    fn send(&self, bytes: &[u8]) -> Result<(), std::io::Error> {
        self.0
            .write_all(bytes)
            .map_err(|error| std::io::Error::other(error.to_string()))
    }

    fn receive(&mut self, out: &mut Vec<u8>) -> Result<usize, std::io::Error> {
        self.0
            .read_available(out)
            .map_err(|error| std::io::Error::other(error.to_string()))
    }
}

/// Why the command could not get anywhere.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Problem {
    /// The service is not there, or not listening.
    #[error("the service cannot be reached: {0}")]
    Unreachable(String),
    /// Something answered on the service's pipe, and it is not the service.
    /// Carried as the finding rather than as a sentence, so the report can name
    /// the two processes.
    #[error("the server on the pipe is not the registered service")]
    Untrusted(hwcockpit_platform::pipe::ServerTrust),
    /// It is there, but the conversation failed.
    #[error(transparent)]
    Conversation(#[from] ClientError),
    /// The command ran and did not get what it asked for. It has already
    /// said why, in words; this is only the exit code.
    #[error("the command did not succeed")]
    Failed,
    /// The same, with an exit code of its own rather than
    /// [`hwcockpit_ipc::exit_code::FAILED`]: an outcome whoever started the
    /// command tells apart from a failure (`floor`, ADR-0263).
    #[error("the command did not succeed and ends with code {0}")]
    Ending(i32),
}

/// Opens a session with the service.
///
/// Returns the greeting as well: who the service thinks is asking and what it
/// will let them do, which is the first thing worth showing.
pub(crate) fn open() -> Result<(Client<Pipe>, HelloResult), Problem> {
    let connection = connect(PIPE_NAME).map_err(|error| Problem::Unreachable(error.to_string()))?;

    // Before a word is said: whoever holds this pipe otherwise answers every
    // question with whatever they like, and would acknowledge a command from an
    // elevated command line without carrying it out. ADR-0006 and ADR-0012 have
    // promised this check since they were written.
    let trust = hwcockpit_platform::pipe::server_trust(
        &connection,
        hwcockpit_platform::registration::SERVICE_NAME,
    )
    .map_err(|error| Problem::Unreachable(error.to_string()))?;
    if !trust.accepted() {
        return Err(Problem::Untrusted(trust));
    }

    let mut client = Client::new(Pipe(connection));

    let greeting = client.hello(
        ClientInfo {
            kind: ClientKind::Cli,
            name: "hwcockpit".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
        },
        ANSWER_WITHIN,
    )?;
    Ok((client, greeting))
}
