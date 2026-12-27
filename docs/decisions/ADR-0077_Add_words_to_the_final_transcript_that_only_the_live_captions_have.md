# ADR-0077: Add words to the final transcript that only the live captions have

- Date: 2026-12-25
- Status: Accepted
- Amends: [ADR-0048](ADR-0048_Save_the_live_transcript_next_to_the_final_transcript.md) (the final transcript
  did not use the live one), [ADR-0050](ADR-0050_Drop_meeting_mic_segments_that_are_leaked_remote_audio.md)
  (the leak rule also judges the captions of the microphone, and learns the owner's level from them),
  [ADR-0068](ADR-0068_Transcribe_a_part_again_that_lost_a_sentence.md) (a segment that repeats itself is
  transcribed again too)
- Related: [#474](https://github.com/daichi-hotta/mojiroku/issues/474),
  [ADR-0069](ADR-0069_Ask_Whisper_for_punctuation_in_Japanese_recordings_and_keep_it_from_skipping_speech.md),
  [ADR-0073](ADR-0073_Transcribe_each_track_of_a_meeting_on_its_own_while_recording.md)

## Context

Whisper hears a meeting twice: in short windows for the live captions, and in windows of up to 30 seconds
after Stop. Until now the second text replaced the first one. Users saw passages that were right during the
meeting come out worse.

Since ADR-0073 both runs work on the same two tracks, and a caption knows its track and its time. So the two
texts can be compared.

### What was measured

The first 90 seconds of 18 public conversations with a track for each side and a transcript made by hand: 10
Japanese Zoom talks ([IngCrowd/japanese-themed-dialogue](https://huggingface.co/datasets/IngCrowd/japanese-themed-dialogue),
CC BY-NC 4.0, only used to measure) and 8 parts of English meetings (AMI, CC BY 4.0, one headset as the
microphone and the others together as the sound of the Mac). Both runs used the shipped model and settings.
Everything was counted twice: all words, and only the content, without fillers and short replies (in
Japanese also by reading, because 「そうだよね」 and 「そうだよねー」 are the same word).

| Error rate, all words / content | Final alone | Live alone | Best possible mix | This decision |
| --- | ---: | ---: | ---: | ---: |
| Japanese, 10 conversations | 28.1% / 15.7% | 25.0% / 16.3% | 19.4% / 9.7% | **22.6% / 12.8%** |
| English, 8 meetings | 24.9% / 17.6% | 25.0% / 18.1% | 22.4% / 15.2% | **23.6% / 16.6%** |

Neither run is the better one, and they disagree on 8% of the Japanese and 4% of the English words. What helps
is to look at the kind of difference. Letters or words gained and lost if the live text were taken at each place:

| Place | Japanese: live better / worse | gained / lost | English: live better / worse | gained / lost |
| --- | ---: | ---: | ---: | ---: |
| Only the live text has words | **58 / 5** of 66 | **254 / 15** | **18 / 4** of 29 | **30 / 6** |
| Both have words, and they differ | 25 / 33 of 70 | 87 / 78 | 15 / 12 of 33 | 21 / 22 |
| Only the final text has words | 6 / 38 of 50 | 8 / 122 | 1 / 16 of 20 | 2 / 27 |

So words that only one run has were nearly always said. Neither run makes up much, but both miss words. Where
both have words, a coin would do as well.

The rule was chosen on ten of the conversations. The other eight were only transcribed afterwards:

| Error rate, all words / content | Final alone | Live alone | This decision |
| --- | ---: | ---: | ---: |
| Japanese, first 5 | 24.5% / 15.2% | 23.6% / 13.6% | 19.6% / 11.5% |
| Japanese, other 5 | 30.6% / 16.0% | 26.0% / 18.2% | 24.7% / 13.6% |
| English, first 5 | 23.6% / 18.3% | 23.9% / 18.8% | 22.2% / 16.9% |
| English, other 3 | 27.5% / 16.2% | 27.2% / 16.3% | 26.8% / 15.8% |

Some details came later, after part of the second group had been read: 「おわり」 in the list of made-up
phrases, and lines of their own for words that were said in a pause. The review of the code added the rules for
numbers, other languages and silent tracks. They change nothing in these recordings, except that three more replies
get lines of their own in each language.

**With the others in the microphone.** In three of the conversations the sound of the Mac was added to the
microphone, 26 dB below the owner's voice, as with speakers instead of headphones:

| Error rate, all words / content | Final alone | Live alone | This decision |
| --- | ---: | ---: | ---: |
| Japanese, 2 conversations | 33.7% / 29.9% | 33.8% / 32.8% | 25.4% / 20.3% |
| English, 1 meeting | 24.9% / 22.6% | 27.7% / 26.4% | 22.0% / 19.5% |

At first a sentence of the others came in as the owner's, because ADR-0050 could not tell how loud the owner
is. With the level from the captions it stayed out, and so did four such lines of the final transcript.

**On a Mac** (M3, 16 GB), the live worker of the app heard eight of the conversations at normal speed, and the
release build made the final transcript:

| Error rate, all words / content | Final alone | Live alone | This decision |
| --- | ---: | ---: | ---: |
| Japanese, 4 conversations | 30.2% / 17.7% | 22.4% / 13.6% | 21.0% / 12.0% |
| English, 4 meetings | 24.1% / 18.2% | 23.4% / 18.1% | 22.5% / 16.5% |

The final transcripts of seven of them took 63 seconds with the captions and 64 without. The first one
is left out, because the Mac was still busy.

**A bug of the final transcript showed up on the way.** In one Japanese recording Whisper wrote a sentence about
Japanese text twice, instead of the last 5 seconds of speech. It came from the sentence that asks for
punctuation (ADR-0069). The check for such text only looked at recordings of one audio window.

## Decision

- **The final transcript is the base. Words that only the captions have are added to it.** The two texts of a
  track are aligned word by word (Japanese letter by letter). Where both agree before and after a place and
  the final transcript has nothing there, the words of the captions go in. An agreement counts from two
  letters or one word on, and only between words that were said within 30 seconds of each other. At the start
  and at the end of a track there is only one side to agree on.
- **Nothing is taken away or replaced.** Where both runs have words and the words differ, the final
  transcript stays.
- **Not added are:**
  - what Whisper writes when nobody speaks (ADR-0031): a text with 「ご視聴」, 「チャンネル登録」 or "for watching",
    or a sentence that holds nothing but phrases such as 「おわり」 and "Thank you";
  - words that the transcript has already at this place;
  - words that would change a number: "10 to 15" is not "10" without two words, and 「五十万円」 is not
    「十万円」. A number does not go in within four words (Japanese letters) of a number that the transcript has,
    unless both texts end a sentence there or it gets a line of its own. Neither do up to four words right
    behind a number or inside an amount: 「10時」 is not 「10時間」. Signs, decimals and ranges such as -$20,
    10.5% and 10-15 are one word;
  - text in another language than the transcript, from a meeting that was recorded with the wrong language
    and transcribed again. A transcript in both languages takes both;
  - anything on a track on which the final run found no word at all;
  - for the microphone, captions that ADR-0050 would drop as the voice of the others.
- **Punctuation, times and speakers of the existing lines stay.** The words go to the sentence they belong
  to, as the pauses in the captions show. Captions that stand alone between two lines, usually a reply or lost
  sentences, become lines of their own with the time of the caption. This happens before the speakers
  are told apart, so new lines get their speaker like all others.
- **The captions also tell how loud the owner is** when the segments do not. ADR-0050 needs three segments with
  nothing but the owner's voice, and drops nothing without them. When the others talk most of the time, few
  segments are that clean. Captions are shorter, so more of them are.
- **A segment that repeats itself is transcribed again on its own**, as in ADR-0068. The new text is used unless
  it is too short for its speech or repeats itself too: then somebody did say it twice.
- **Adding words costs no Whisper run.** An hour of speech takes well under a second.
- **Only with Whisper as the model of the final transcript**, because only that was measured. A recording
  without captions, or with captions from before schema v16 (no track, no times), gets no words added.
  Transcribing a recording again uses its captions again.

## Alternatives

Each row is the change against only adding words, over all 18 conversations, in points (minus is better).

| Also ... | Japanese, all / content | English, all / content |
| --- | ---: | ---: |
| take the live words wherever both have words | 0.0 / −0.1 | 0.0 / +0.2 |
| take them where Whisper was surer of them (by 0.4 per token) | −0.8 / −1.1 | −0.1 / −0.1 |
| take them where they are longer, by 4 letters or 2 words | −1.0 / −0.6 | +0.2 / +0.2 |
| add captions from a pause where the final text has up to 4 letters or 2 words | −0.3 / +0.1 | 0.0 / 0.0 |

- **Replace words where Whisper was surer of the live ones:** the only one that helped in both languages, but it
  needs the certainty of each word in the database, which is not saved today. Half of the gain in Japanese came
  from one place of 19 letters. It can be added later.
- **Replace words with a longer live text:** the same place gives half of the gain in Japanese, and English got
  worse. A caption that made something up is often longer.
- **Add captions from a pause also where both have words:** it would bring back parts of the sentences that stay
  lost, see below. But the captions of a voice that leaked into the microphone are often made up, and come in this
  way too: in the English recording with a leak 25.4% of the words were wrong instead of 22.0%. With no limit to
  the words of the final text it was worse without a leak too, because Whisper's times are off by seconds now and
  then, and a passage came twice.
- **Transcribe each place that differs a third time, or let the summary model choose:** not measured. A Japanese
  conversation has about 12 such places a minute, and one more short run for each would nearly double the time
  after Stop.
- **Drop the leaked segments first and add words afterwards:** a word of the owner between two leaks would come
  in more often. But captions that hold a leak together with the owner's voice are not dropped, and then their
  leaked words are added too, because the segment they match is gone. In the recording where it matters
  most, 23.6% of the words were wrong instead of 18.6%.
- **Remove words that the captions do not have:** the captions miss words too, see the table above.
- **Add only content, without fillers and replies:** needs a list of fillers for each language, and a short 「うん」
  can be the answer to a question. On seven of the Japanese conversations 24.2% of all words were wrong, instead of
  20.5%.

## Consequences

- Fewer errors than either run alone in both languages. In no conversation did the content get worse by more
  than one point. Of 122 Japanese and 136 English sentences the final transcript had lost 3 and 5, the captions 2
  and 7, and together they lose 2 and 5 (a sentence is lost when less than 30% of its content is there).
- **Some words that a caption had are still missing**, where the final transcript has other words in the same
  place. In three of the 122 Japanese sentences the captions had clearly more, such as 「もう」「そんなに」 where the
  final transcript has only 「えー」.
- More short replies such as 「うんうん」 appear, because the captions catch them and they were said. The Japanese
  transcripts have 162 lines instead of 135.
- Punctuation is as dense as before (「。」 34 instead of 36 per 1,000 letters, 「、」 67 as before).
- A word that a caption made up between two words that both runs have comes in too, if it is not on the short
  list. That was the case in 5 of 66 Japanese and 4 of 29 English places, and the rules against made-up and
  doubled words catch the three largest of them.
- Words that both runs got wrong, or that the final transcript replaced by others, stay wrong. The best possible
  mix shows what is left: about 3 points in Japanese and 1 in English.
- The numbers come from 27 minutes of talk. How to measure again:
  [eval/stt/README.md](../../eval/stt/README.md#final-transcript-with-the-words-of-the-captions).
