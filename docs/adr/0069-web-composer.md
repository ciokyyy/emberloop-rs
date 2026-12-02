# The composer keeps drafts local, records voice through Groq and expands skills

Drafts are text only in localStorage, uploads clear optimistically, and a voice note records, transcribes through Groq, and lands in the draft for the user to edit. A leading `/<word>` lists skills while the cursor is still inside that word, and a known name expands to the read instruction.

Decisions this ADR takes over (the swept comments restated these):

- Slash commands: a leading `/<word>` with the cursor still in that word lists skills; a known name, typed or picked, expands to the read instruction and the rest as typed.
- The cursor-at-start query is the whole first word while a slash leads it.
- Skill expansion lives in `composer.ts`, not in the component: `skillQuery` names the word being typed and `expandSkill` builds the instruction; a one-shot Goldfish Session shows no composer.
- Files: images reach the model, every other file is only saved on the daemon side; a text-only model takes the other files but refuses the images.
- Clearing optimistically right away keeps slow uploads from leaving stale text or previews behind.
- The daemon appends the saved attachment paths to the prompt, so the composer compares the user's words only.
- A voice note records, the Groq transcript lands in the draft for the user to edit and send; the upload posts a raw audio body whose content type overrides the JSON default.
- Recording keeps the screen awake: a sleeping screen ends the capture, and the browser drops the lock when the page hides, so the lock is re-requested.
- Groq's upload cap is mirrored from the daemon's `MAX_AUDIO_BYTES`; the first recording type the browser can make is used and `undefined` lets `MediaRecorder` choose.
- A transcript is placed where the selection was, with a space when the text before it has none.

Modules: `web/src/lib/components/Composer.svelte`, `web/src/lib/components/composer.ts`, `web/src/lib/voice.ts`
