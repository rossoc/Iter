//! `iter listen`: the microphone cut into turns and transcribed (ears), a Claude session that
//! drives iter (brain), and `say` (mouth), in a loop that writes only the user's words to the
//! transcript. Started by `iter-cli`'s `main.rs` under the cargo feature `voice`.
//!
//! The tests of task 344 came first; the modules they name (`audio`, `gate`, `transcript`,
//! `brain`, `mouth`, `awaiting`, `listen`, `ingest`, `models`) are written in step s10-s12.

#[cfg(test)]
mod audio_tests;
#[cfg(test)]
mod brain_tests;
#[cfg(test)]
mod ingest_tests;
#[cfg(test)]
mod listen_tests;
#[cfg(test)]
mod models_tests;
#[cfg(test)]
mod transcript_tests;
