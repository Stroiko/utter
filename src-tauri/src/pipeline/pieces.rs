//! Long dictations are transcribed piece by piece while the user is still talking, so the wait
//! after key release depends on the last few seconds only, not on how long they talked.
//!
//! A piece ends at a pause. Transcribed on its own, each piece would read as a separate utterance
//! (a capital at the start, a full stop at the end, even mid-sentence). So each piece is
//! transcribed together with a few seconds of audio on both sides, and only the words said inside
//! the piece are kept: the model hears the sentence around the cut and punctuates it the way it
//! does in one pass.
//!
//! A dictation too short to cut is transcribed in one pass at the end, exactly as before.

use std::time::{Duration, Instant};

use crate::asr::{Transcriber, Word};

const RATE: usize = 16_000;
/// Loudness is measured over stretches this long (20 ms).
const FRAME: usize = RATE / 50;
/// A piece is cut once this much audio is waiting to be transcribed (plus the context after it).
const PILE: usize = 15 * RATE;
/// Audio transcribed on each side of a piece so the model hears what surrounds it.
const CONTEXT: usize = 3 * RATE;
/// A piece is never shorter than this.
const MIN_PIECE: usize = 5 * RATE;
/// Quiet for at least this long is a pause (300 ms).
const PAUSE_FRAMES: usize = 15;
/// A frame is quiet when it is below this share of the loud parts of the waiting audio (-20 dB),
const QUIET_SHARE: f32 = 0.1;
/// or, in a noisy room where nothing gets that quiet, within this factor of the background noise
/// (the quietest frames of the waiting audio),
const NOISE_MARGIN: f32 = 1.5;
/// but never above this share of the loud parts (-6 dB): that is speech.
const QUIET_LIMIT: f32 = 0.5;
/// With no pause at all in this much waiting audio, a cut is made anyway, at the best place there is.
const MAX_PILE: usize = 30 * RATE;
/// The shortest quiet between two words that such a cut settles for (100 ms).
const GAP_FRAMES: usize = 5;

/// A recording being transcribed as it grows.
#[derive(Default)]
pub struct Pieces {
    /// Everything recorded so far, 16 kHz mono.
    audio: Vec<f32>,
    /// Audio before this is transcribed; its words are in `words`.
    done: usize,
    words: Vec<String>,
    asr: Duration,
    pieces: usize,
}

/// A whole dictation, transcribed.
pub struct Finished {
    pub text: String,
    /// The whole recording, 16 kHz mono.
    pub samples: Vec<f32>,
    /// Time spent in speech recognition, over all pieces.
    pub asr: Duration,
    /// Pieces transcribed before the last one (0 for a dictation done in one pass).
    pub pieces: usize,
}

impl Pieces {
    /// Adds newly recorded audio (16 kHz mono).
    pub fn push(&mut self, audio: &[f32]) {
        self.audio.extend_from_slice(audio);
    }

    /// Whether a piece can be transcribed now.
    pub fn ready(&self) -> bool {
        self.next_cut().is_some()
    }

    /// Transcribes the next piece if enough audio is waiting and there is somewhere to cut.
    /// Returns whether it did. After an error nothing is lost: the same piece is tried again.
    pub fn advance<T: Transcriber + ?Sized>(&mut self, transcriber: &mut T, vocabulary: &[String]) -> anyhow::Result<bool> {
        let Some(cut) = self.next_cut() else { return Ok(false) };
        let from = self.done.saturating_sub(CONTEXT);
        let to = (cut + CONTEXT).min(self.audio.len());
        let words = self.timed(transcriber, from, to, vocabulary)?;
        self.keep(words, from, cut);
        self.done = cut;
        self.pieces += 1;
        Ok(true)
    }

    /// Transcribes what is left and returns the whole dictation.
    pub fn finish<T: Transcriber + ?Sized>(mut self, transcriber: &mut T, vocabulary: &[String]) -> anyhow::Result<Finished> {
        while self.advance(transcriber, vocabulary)? {}
        let text = if self.done == 0 {
            let started = Instant::now();
            let text = transcriber.transcribe(&self.audio, vocabulary)?;
            self.asr += started.elapsed();
            text.trim().to_string()
        } else {
            let from = self.done.saturating_sub(CONTEXT);
            let words = self.timed(transcriber, from, self.audio.len(), vocabulary)?;
            self.keep(words, from, usize::MAX);
            self.words.join(" ")
        };
        Ok(Finished { text, samples: self.audio, asr: self.asr, pieces: self.pieces })
    }

    fn timed<T: Transcriber + ?Sized>(&mut self, transcriber: &mut T, from: usize, to: usize, vocabulary: &[String]) -> anyhow::Result<Vec<Word>> {
        let started = Instant::now();
        let words = transcriber.transcribe_words(&self.audio[from..to], vocabulary);
        self.asr += started.elapsed();
        words
    }

    /// Keeps the words said between `done` and `until`. `from` is where the transcribed audio began.
    fn keep(&mut self, words: Vec<Word>, from: usize, until: usize) {
        for word in words {
            let said_at = from + ((word.start_ms + word.end_ms) / 2) as usize * RATE / 1000;
            let text = word.text.trim();
            if said_at >= self.done && said_at < until && !text.is_empty() {
                self.words.push(text.to_string());
            }
        }
    }

    /// Where the next piece ends, once enough audio is waiting.
    fn next_cut(&self) -> Option<usize> {
        let waiting = self.audio.len() - self.done;
        if waiting < PILE + CONTEXT {
            return None;
        }
        // Not a piece shorter than the minimum, and leave the context after the cut. Only the
        // audio the cut can be in is looked at: what comes later must not change what counts as
        // quiet here.
        let to = (waiting - CONTEXT).min(MAX_PILE);
        find_cut(&self.audio[self.done..self.done + to], MIN_PIECE, waiting >= MAX_PILE + CONTEXT).map(|cut| self.done + cut)
    }
}

/// How loud each 20 ms of `audio` is (RMS).
fn levels(audio: &[f32]) -> Vec<f32> {
    audio.as_chunks::<FRAME>().0.iter().map(|f| (f.iter().map(|s| s * s).sum::<f32>() / FRAME as f32).sqrt()).collect()
}

/// A place to cut `audio` at or after sample `from`, in the middle of a pause: the latest pause
/// in the first `PILE` of it, else the first one after that.
///
/// A pause in the first `PILE` is judged against that much audio alone, so it is found the same
/// way whether the recording arrives a second at a time (the microphone) or all at once (a file).
///
/// With `force` there has to be a cut: failing a pause, a shorter gap between words will do, and
/// failing that (speech over steady noise never gets quiet) the quietest moment.
fn find_cut(audio: &[f32], from: usize, force: bool) -> Option<usize> {
    let levels = levels(audio);
    let (first, last) = (from.div_ceil(FRAME), levels.len());
    if first >= last {
        return None;
    }
    let early = &levels[..last.min(PILE / FRAME)];
    if first < early.len()
        && let Some(cut) = quiet_stretch(early, first, quiet_level(early), PAUSE_FRAMES)
    {
        return Some(cut * FRAME);
    }
    let quiet = quiet_level(&levels);
    let gaps: &[usize] = if force { &[PAUSE_FRAMES, GAP_FRAMES] } else { &[PAUSE_FRAMES] };
    if let Some(cut) = gaps.iter().find_map(|frames| quiet_stretch(&levels, first, quiet, *frames)) {
        return Some(cut * FRAME);
    }
    if !force || last - first < GAP_FRAMES {
        return None;
    }
    let energy = |start: usize| levels[start..start + GAP_FRAMES].iter().map(|l| l * l).sum::<f32>();
    let quietest = (first..=last - GAP_FRAMES).min_by(|a, b| energy(*a).total_cmp(&energy(*b)))?;
    Some((quietest + GAP_FRAMES / 2) * FRAME)
}

/// The loudness below which a frame of this audio counts as quiet.
fn quiet_level(levels: &[f32]) -> f32 {
    let mut sorted = levels.to_vec();
    sorted.sort_by(f32::total_cmp);
    let (loud, noise) = (sorted[sorted.len() * 95 / 100], sorted[sorted.len() * 2 / 100]);
    (loud * QUIET_SHARE).max(noise * NOISE_MARGIN).min(loud * QUIET_LIMIT)
}

/// The middle (as a frame) of a stretch of at least `frames` quiet frames from `first` on: the
/// latest one in the first `PILE` of the audio, else the first one after that.
fn quiet_stretch(levels: &[f32], first: usize, quiet: f32, frames: usize) -> Option<usize> {
    let (mut best, mut start) = (None, first);
    while start < levels.len() {
        if levels[start] > quiet {
            start += 1;
            continue;
        }
        let mut end = start;
        while end < levels.len() && levels[end] <= quiet {
            end += 1;
        }
        if end - start >= frames {
            let middle = (start + end) / 2;
            if middle * FRAME > PILE {
                return best.or(Some(middle));
            }
            best = Some(middle);
        }
        start = end;
    }
    best
}

/// A stand-in speech model and made-up speech for it, for tests here and in the pipeline.
#[cfg(test)]
pub(crate) mod fake {
    use super::RATE;
    use crate::asr::{Transcriber, Word};

    pub const WORD: usize = RATE * 2 / 5; // each word is 0.4 s of sound
    pub const GAP: usize = RATE / 10; // 0.1 s between words: not a pause
    pub const PAUSE: usize = RATE / 2; // 0.5 s: a pause

    /// Stand-in for the speech model. A word is a stretch of constant loudness, and the loudness
    /// says which word it is. Like the real model, it reads whatever it is given as one whole
    /// utterance: the first word gets a capital and the last a full stop.
    #[derive(Default)]
    pub struct ToneModel {
        /// Length of the audio in each call, and whether word times were asked for.
        pub calls: Vec<(usize, bool)>,
        /// The dictionary given in each call.
        pub vocabularies: Vec<Vec<String>>,
        /// Fail once, after letting this many calls for word times through.
        pub fail_after: Option<usize>,
    }

    fn amplitude(word: usize) -> f32 {
        0.2 + word as f32 * 0.001
    }

    impl ToneModel {
        fn words(&mut self, samples: &[f32]) -> Vec<Word> {
            let mut words: Vec<Word> = Vec::new();
            let mut i = 0;
            while i < samples.len() {
                if samples[i] < 0.1 {
                    i += 1; // silence, or background noise
                    continue;
                }
                let start = i;
                while i < samples.len() && samples[i] == samples[start] {
                    i += 1;
                }
                let number = ((samples[start] - 0.2) / 0.001).round() as usize;
                words.push(Word { text: format!("w{number}"), start_ms: (start * 1000 / RATE) as u64, end_ms: (i * 1000 / RATE) as u64 });
            }
            if let Some(first) = words.first_mut() {
                first.text = first.text.to_uppercase();
            }
            if let Some(last) = words.last_mut() {
                last.text.push('.');
            }
            words
        }
    }

    impl Transcriber for ToneModel {
        fn transcribe(&mut self, samples: &[f32], vocabulary: &[String]) -> anyhow::Result<String> {
            self.calls.push((samples.len(), false));
            self.vocabularies.push(vocabulary.to_vec());
            Ok(self.words(samples).into_iter().map(|w| w.text).collect::<Vec<_>>().join(" "))
        }

        fn transcribe_words(&mut self, samples: &[f32], vocabulary: &[String]) -> anyhow::Result<Vec<Word>> {
            match self.fail_after {
                Some(0) => {
                    self.fail_after = None;
                    anyhow::bail!("model failed");
                }
                Some(left) => self.fail_after = Some(left - 1),
                None => {}
            }
            self.calls.push((samples.len(), true));
            self.vocabularies.push(vocabulary.to_vec());
            Ok(self.words(samples))
        }
    }

    /// `count` words, with a pause after every `pause_every`-th word (0 = never) and a short gap
    /// after the others.
    pub fn speech(count: usize, pause_every: usize) -> Vec<f32> {
        let mut audio = Vec::new();
        for word in 0..count {
            audio.extend(std::iter::repeat_n(amplitude(word), WORD));
            let pause = pause_every > 0 && (word + 1) % pause_every == 0;
            audio.extend(std::iter::repeat_n(0.0, if pause { PAUSE } else { GAP }));
        }
        audio
    }

    /// The same speech in a room with steady background noise.
    pub fn over_noise(mut audio: Vec<f32>, noise: f32) -> Vec<f32> {
        audio.iter_mut().filter(|s| **s == 0.0).for_each(|s| *s = noise);
        audio
    }

    pub fn one_pass(audio: &[f32]) -> String {
        ToneModel::default().transcribe(audio, &[]).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::fake::*;
    use super::*;

    /// Feeds `audio` a second at a time, transcribing pieces as they become ready (as the app does
    /// while the key is held), then finishes.
    fn dictate(audio: &[f32], model: &mut ToneModel) -> Finished {
        let mut pieces = Pieces::default();
        for second in audio.chunks(RATE) {
            pieces.push(second);
            pieces.advance(model, &[]).unwrap();
        }
        pieces.finish(model, &[]).unwrap()
    }

    #[test]
    fn a_short_dictation_is_transcribed_in_one_pass_at_the_end() {
        let audio = speech(30, 5); // about 17 s
        let mut model = ToneModel::default();
        let done = dictate(&audio, &mut model);
        assert_eq!(done.text, one_pass(&audio));
        assert_eq!(model.calls, vec![(audio.len(), false)], "one call, on the whole recording");
        assert_eq!(done.pieces, 0);
        assert_eq!(done.samples, audio);
    }

    #[test]
    fn a_long_dictation_reads_the_same_as_one_pass() {
        let audio = speech(200, 4); // about 2 minutes, a pause every 4 words
        let mut model = ToneModel::default();
        let done = dictate(&audio, &mut model);
        assert_eq!(done.text, one_pass(&audio), "no capitals or full stops at the cuts, no word lost or said twice");
        assert!(done.pieces >= 5, "{} pieces", done.pieces);
        assert_eq!(done.samples, audio);
    }

    #[test]
    fn the_wait_after_release_does_not_grow_with_the_dictation() {
        let last_call = |words: usize| {
            let mut model = ToneModel::default();
            dictate(&speech(words, 4), &mut model);
            model.calls.last().unwrap().0
        };
        // What is left to transcribe at release: at most the pile, a second more that arrived
        // since the last look, and the context on each side.
        let limit = PILE + RATE + 2 * CONTEXT;
        assert!(last_call(100) <= limit, "1 minute: {} samples left", last_call(100));
        assert!(last_call(500) <= limit, "5 minutes: {} samples left", last_call(500));
    }

    #[test]
    fn a_piece_is_cut_in_the_middle_of_a_pause() {
        // 20 s of words with one pause, 10 s in.
        let mut audio = speech(20, 0);
        let pause_at = audio.len();
        audio.extend(std::iter::repeat_n(0.0, PAUSE));
        audio.extend(speech(20, 0));
        let mut pieces = Pieces::default();
        pieces.push(&audio);
        assert_eq!(pieces.next_cut(), Some(pause_at + PAUSE / 2 - GAP / 2), "the gap before the pause is part of it");
    }

    #[test]
    fn nothing_is_cut_until_enough_audio_is_waiting() {
        let audio = speech(60, 4);
        let mut pieces = Pieces::default();
        pieces.push(&audio[..PILE + CONTEXT - 1]);
        assert_eq!(pieces.next_cut(), None);
        pieces.push(&audio[PILE + CONTEXT - 1..PILE + CONTEXT]);
        assert!(pieces.next_cut().is_some());
    }

    #[test]
    fn with_pauses_everywhere_the_cut_is_the_latest_one_in_the_first_15_seconds() {
        let audio = speech(60, 2); // a pause every 1.4 s
        let mut pieces = Pieces::default();
        pieces.push(&audio[..20 * RATE]);
        let cut = pieces.next_cut().unwrap();
        assert!(cut > 13 * RATE && cut <= PILE, "cut at {cut}");
        assert_eq!(audio[cut], 0.0);
    }

    #[test]
    fn with_no_pause_in_the_first_15_seconds_the_cut_waits_for_the_next_one() {
        // 20 s of words, a pause, more words.
        let mut audio = speech(40, 0);
        let pause_at = audio.len();
        audio.extend(std::iter::repeat_n(0.0, PAUSE));
        audio.extend(speech(20, 0));
        let mut pieces = Pieces::default();
        pieces.push(&audio[..22 * RATE]);
        assert_eq!(pieces.next_cut(), None, "the pause is too recent: no context after it yet");
        pieces.push(&audio[22 * RATE..24 * RATE]);
        assert_eq!(pieces.next_cut(), Some(pause_at + PAUSE / 2 - GAP / 2));
    }

    #[test]
    fn the_same_audio_is_cut_in_the_same_places_live_or_all_at_once() {
        let audio = speech(200, 4);
        let (mut live, mut at_once) = (ToneModel::default(), ToneModel::default());
        dictate(&audio, &mut live);
        let mut pieces = Pieces::default();
        pieces.push(&audio);
        pieces.finish(&mut at_once, &[]).unwrap();
        assert_eq!(live.calls, at_once.calls);
    }

    #[test]
    fn speech_without_a_pause_is_cut_at_its_quietest_spot_after_30_seconds() {
        let audio = speech(200, 0); // 100 s, never more than 0.1 s between words
        let mut pieces = Pieces::default();
        pieces.push(&audio[..MAX_PILE + CONTEXT - 1]);
        assert_eq!(pieces.next_cut(), None, "no pause, and not yet waiting long enough");
        pieces.push(&audio[MAX_PILE + CONTEXT - 1..MAX_PILE + CONTEXT]);
        let cut = pieces.next_cut().expect("a cut");
        assert_eq!(audio[cut], 0.0, "between two words");

        let mut model = ToneModel::default();
        assert_eq!(dictate(&audio, &mut model).text, one_pass(&audio));
    }

    #[test]
    fn pauses_are_still_found_over_background_noise() {
        // The noise is 15 dB below the speech: nothing ever drops 20 dB below it.
        let audio = over_noise(speech(200, 4), 0.05);
        let mut pieces = Pieces::default();
        pieces.push(&audio[..PILE + CONTEXT]);
        let cut = pieces.next_cut().expect("a cut without waiting for 30 s");
        let pause = &audio[cut - PAUSE / 2 + GAP..cut + PAUSE / 2 - GAP];
        assert!(pause.iter().all(|s| *s == 0.05), "the cut is in the middle of a pause, not a gap between words");

        let mut model = ToneModel::default();
        assert_eq!(dictate(&audio, &mut model).text, one_pass(&audio));
    }

    #[test]
    fn noise_as_loud_as_quiet_speech_gets_a_cut_at_its_quietest_moment() {
        // Background only 6 dB below the speech: no stretch counts as quiet, so after 30 s the
        // cut goes where the sound is lowest, which is still between two words.
        let audio = over_noise(speech(200, 4), 0.16);
        let mut pieces = Pieces::default();
        pieces.push(&audio[..MAX_PILE + CONTEXT - 1]);
        assert_eq!(pieces.next_cut(), None);
        pieces.push(&audio[MAX_PILE + CONTEXT - 1..MAX_PILE + CONTEXT]);
        let cut = pieces.next_cut().expect("a cut");
        assert_eq!(audio[cut], 0.16, "between two words");
    }

    #[test]
    fn a_recording_that_arrives_all_at_once_is_still_cut_into_pieces() {
        // The test recorder (a WAV file) hands everything over at the end.
        let audio = speech(120, 4);
        let mut model = ToneModel::default();
        let mut pieces = Pieces::default();
        pieces.push(&audio);
        let done = pieces.finish(&mut model, &[]).unwrap();
        assert_eq!(done.text, one_pass(&audio));
        let longest = model.calls.iter().map(|c| c.0).max().unwrap();
        assert!(longest <= PILE + RATE + 2 * CONTEXT, "no call on more than a piece and its context: {longest}");
    }

    #[test]
    fn silence_gives_no_words() {
        let mut model = ToneModel::default();
        let done = dictate(&vec![0.0; 40 * RATE], &mut model);
        assert_eq!(done.text, "");
    }

    #[test]
    fn a_failed_piece_is_tried_again() {
        let audio = speech(60, 4);
        let mut model = ToneModel { fail_after: Some(0), ..Default::default() };
        let mut pieces = Pieces::default();
        pieces.push(&audio);
        assert!(pieces.advance(&mut model, &[]).is_err());
        assert_eq!(pieces.finish(&mut model, &[]).unwrap().text, one_pass(&audio));
    }

    #[test]
    fn a_later_piece_that_fails_keeps_the_words_before_it() {
        let audio = speech(120, 4);
        let mut model = ToneModel { fail_after: Some(2), ..Default::default() };
        let mut pieces = Pieces::default();
        pieces.push(&audio);
        assert!(pieces.advance(&mut model, &[]).unwrap());
        assert!(pieces.advance(&mut model, &[]).unwrap());
        assert!(pieces.advance(&mut model, &[]).is_err());
        assert_eq!(pieces.finish(&mut model, &[]).unwrap().text, one_pass(&audio), "no word lost or said twice");
    }

    /// Quiet talking for 24 s, then much louder (the speaker leans in to the microphone).
    fn soft_then_loud() -> Vec<f32> {
        let mut audio: Vec<f32> = speech(40, 4).iter().map(|s| s * 0.15).collect();
        audio.extend(speech(160, 4).iter().map(|s| s * 2.0));
        audio
    }

    #[test]
    fn loud_speech_later_does_not_make_quiet_speech_look_like_a_pause() {
        // All of it is there at once. Judged against the loud part, the whole soft part would
        // count as quiet and be cut mid-word.
        let audio = soft_then_loud();
        let mut pieces = Pieces::default();
        pieces.push(&audio);
        let cut = pieces.next_cut().expect("a cut");
        let around = &audio[cut - PAUSE / 2 + GAP..cut + PAUSE / 2 - GAP];
        assert!(around.iter().all(|s| *s == 0.0), "the cut at {cut} is in the middle of a pause");
    }

    #[test]
    fn speech_that_changes_loudness_is_cut_the_same_live_or_all_at_once() {
        let audio = soft_then_loud();
        let (mut live, mut at_once) = (ToneModel::default(), ToneModel::default());
        dictate(&audio, &mut live);
        let mut pieces = Pieces::default();
        pieces.push(&audio);
        pieces.finish(&mut at_once, &[]).unwrap();
        assert_eq!(live.calls, at_once.calls);
    }
}
