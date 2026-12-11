# Quota line

A thin line under a Session's header shows how much of the model's subscription quota is used.

- It appears for Claude, Antigravity and ChatGPT (Codex) models. API-key models show nothing.
- It reads `5-hour 42% [bar] resets in 2h 10m`, the 5-hour window first.
- Click or tap it to step to the next window (Weekly, Daily, and so on), then back to the start.
- It reloads when a turn ends and when you open the Session. The daemon caches each provider's answer for 60 seconds, so quick turns do not call the provider again.

Example: open a Claude Session, finish a turn, and the percentage rises. Click the line to see the Weekly figure.
