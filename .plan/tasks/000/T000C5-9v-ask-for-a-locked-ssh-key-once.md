---
id: T000C5
title: Ask for a locked SSH key once
kind: task
status: todo
parent: T000B9
labels: [feature, core, tui]
---

# T000C5: Ask for a locked SSH key once

Following a server in the background can't stop to ask for a passphrase. It's asked for once, by a key press, and then
serves both git and Gerrit's commands.

## Design

- **Nothing in the background asks.** With a locked key, the header says so and names the key to press.
- **`ssh-add` asks in the terminal,** for the agent that's there, or one that hark starts and that ends with it. hark
  never sees the passphrase.
- **A key that wants a touch each time** may need one SSH connection that's kept open, for git and Gerrit alike.

## To settle

- Whether a kept connection works with a real hardware key, and with Gerrit's own SSH server. Neither has been tried.

## Done when

- With a locked key, one passphrase does for every fetch until the terminal UI closes.
