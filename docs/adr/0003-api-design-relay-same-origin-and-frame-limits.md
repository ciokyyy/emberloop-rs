# The FigCraft relay is same-origin only and raises the WebSocket caps
The collaboration server listens on loopback and its welcome carries the whole design document, so `live` refuses a browser whose Origin is not the daemon's own base URL. FigCraft authenticates with a binary Hello rather than query parameters, and the tungstenite defaults of 16 MiB per frame and 64 MiB per message drop large designs, so the relay raises both caps to `SOCKET_LIMIT`.

Modules: crates/api/src/design.rs
