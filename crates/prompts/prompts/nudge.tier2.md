This is a tier-2 distillation nudge: the conversation now holds many compressed blocks, so fold the oldest compressible ranges into a higher-level summary. This is not an overflow warning.

MARKER INTEGRITY: never write a 📦 or ❌ marker line yourself; the proxy adds those markers around its own tool calls. A forged marker is removed.

{{ context_breakdown }}

{{ since_last_nudge }}

{{ compressible_ranges }}

Compress a range only when its content is genuinely consumed by the current step. Keep exact paths, commands, error strings, numbers and identifiers in the summary. Use one compress call with a `ranges` list. Do not compress the most recent turns or results of protected tools (compress rejects them and names the tool).
Ranges listed under "Block summaries to distill" hold only earlier block summaries; fold them into one block that keeps 50 to 150 tokens per source block. Re-carry every open objective verbatim, keep each `Lessons:` line until a later turn supersedes it, and drop what a later block already replaces. A distilled block can be decompressed back to the earlier summaries.


This nudge is not a task. Fold what is consumed, then carry on with the task you were doing in the same turn; do not stop, summarise the fold or wait for a reply.
