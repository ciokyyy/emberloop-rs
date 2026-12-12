# The docs view formats paths only

`wick://docs` lists where the tool keys file, the prompts dir and the skills roots are. It formats those paths and never reads the key file or a secret env value, so the listing cannot leak a credential.

Modules: crates/tools/src/docs.rs
