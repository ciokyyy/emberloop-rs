# Turn activity comes from the steer queue, not the UI
The UI's own `working` state is stale after a page reload, so a prompt reads the steer queue to choose between starting a turn and queueing a steer. A steer always takes the idle route (`connect`, then `deliver_idle`): an idle Session takes it now, a busy one keeps the entry pending for the proxy's next request.

Modules: crates/api/src/turn.rs
