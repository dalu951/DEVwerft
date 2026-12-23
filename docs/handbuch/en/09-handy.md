# DEVwerft on your phone

With the companion app you see on the go what your agents are working on, and answer their questions.

> The companion app is not in the app stores or on the release page yet. For now you have to build it yourself. The file README.md in the source code explains how.

## Pair your phone

1. On your computer, open **Phone** and click “Pair phone …”.
2. Open the app on your phone and scan the QR code.
3. Done. The phone appears in the list on your computer.

The code is valid for five minutes and for one device only. Without a camera, copy the pairing text and paste it into the app.

## What you can do on the go

- follow running sessions and runs live
- answer questions and give approvals
- see the state of your projects
- start and stop tasks, if you allowed remote control on your computer
- read whole conversations and keep writing to the agent, if you allow both

Your computer has to be on and DEVwerft has to be running.

## Keep writing

1. On your computer, open **Phone** and turn on “Allow remote control from paired phones”, “Show history on the phone” and “Accept messages from the phone” under “Security & connection”. Click “Save”.
2. On your phone, tap a session. You find earlier ones under “Projects” with “History”.
3. Write your message at the bottom and tap “Send”.

If the agent is still working, your message waits until it is done. Until then you can withdraw it. From the phone, the agent always works at the “Careful” level, even if the session is allowed more on your computer. Kimi Code doesn't have this level, so you can only continue its sessions on your computer.

What you write on your phone also shows up in the history on your computer, where you can simply carry on. The phone does not store any conversations.

## Getting a hint when something is waiting

You don't need the companion app for this, but the free app ntfy from your phone's app store.

1. Open **Waiting for you** and turn on “Also notify my phone” under “Notifications”.
2. Click “Suggest an address” and then “Save notifications”.
3. In the ntfy app, subscribe to exactly this topic. It is the last part of the address.
4. Click “Send a test to my phone”.

Your phone only shows “Something is waiting for you.”, never a project or task. Anyone who knows the address can see when a hint arrives, so keep it to yourself. If you run your own ntfy server, enter its address.

## Security

- The connection is encrypted and goes directly to your computer where possible. If that doesn't work, a relay server of the iroh project passes on the encrypted data. It cannot read along. You can also enter your own.
- Remote control, history and messages are off until you turn them on. You can turn each of them off again at any time, and it takes effect immediately.
- Lost your phone? Remove it from the list on your computer. The device is disconnected immediately.
