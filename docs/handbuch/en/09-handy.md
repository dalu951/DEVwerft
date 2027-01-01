# DEVwerft on your phone

With the companion app you see on the go what your agents are working on, and answer their questions.

> The companion app is not in the app stores or on the release page yet. For now you have to build it yourself. The file README.md in the source code explains how.

## Trying it without a computer

Tap “Try it without a computer” in the app. You see all features with made-up examples, and nothing is sent. “End demo” takes you back.

## Pair your phone

1. On your computer, open **Connections → Phone** and click “Pair phone …”.
2. Open the app on your phone and scan the QR code.
3. Done. The phone appears in the list on your computer.

The code is valid for five minutes and for one device only. Without a camera, copy the pairing text and paste it into the app.

## What you can do on the go

- follow running sessions and runs live
- answer questions and give approvals
- have a question explained simply with the circled ?, if you allowed remote control on your computer
- see the state of your projects
- see when work continues after a usage limit, and continue it right away if you accept messages from the phone
- start and stop tasks, if you allowed remote control on your computer
- look at “My product”, answer its questions and ask for changes, if you allow it
- see whether your published products are running, if you allow “My product”
- look at pins, answer them, stop them and continue them, if you allow it
- start a new product with an idea and photos, if you allow it
- check what changed in the code and how pull requests and CI are doing, if you allow it
- read whole conversations and keep writing to the agent, if you allow both

Your computer has to be on and DEVwerft has to be running. If your phone was briefly offline, it reconnects by itself and catches up.

## Keep writing

1. On your computer, open **Connections → Phone** and turn on “Allow remote control from paired phones”, “Show history on the phone” and “Accept messages from the phone” under “Security & connection”. Click “Save”.
2. On your phone, tap a session. You find earlier ones under “Projects” with “History”.
3. Write your message at the bottom and tap “Send”.

If the agent is still working, your message waits until it is done. Until then you can withdraw it. From the phone, the agent always works at the “Careful” level, even if the session is allowed more on your computer.

If your agent has reached its usage limit, you see that at the very top, with the time if the work continues by itself. Tap “Continue now” to carry on right away, for example when the limit is already over. A restart scheduled on your computer then no longer applies. You can only schedule and cancel on your computer.

What you write on your phone also shows up in the history on your computer, where you can simply carry on. The phone does not store any conversations.

## “My product” on the go

1. On your computer, open **Connections → Phone** and turn on “Show “My product” on the phone” under “Security & connection”. To answer you also need “Accept answers and wishes from the phone” and remote control. Click “Save”.
2. On your phone, tap “My product” under “Projects”. If something is waiting for you there, it is shown at the very top right away, even while you are looking at something else.

You see how far your product is, and the pictures from trying it out in the browser. Tap a picture to see it large. You confirm what should be built, answer the questions about it, pick a suggestion or give a tip when something doesn't work, and send wishes. Attaching files to wishes, letting another agent take over, going back and publishing only work on your computer.

Once your product is published, “Projects” shows whether it is running and when DEVwerft last checked. If something is wrong, a hint appears at the top. Tap it to see what happened. If your product reports errors from live use, “Have the errors repaired” sends them to your agent. You see how far the repair is. Afterwards you put the finished fix online on your computer.

## Pins on the go

1. On your computer, open **Connections → Phone** and turn on “Show pins on the phone” under “Security & connection”. To answer, stop and continue you also need “Steer pins from the phone” and remote control. Click “Save”.
2. On your phone, tap the button with the number of pins under “Projects”. If one of them needs you, that is also shown at the very top.

You see what the lead said last, what each pin is doing and what it reports. Write a message to a pin and tap “Send”. If it was stopped or stuck, it carries on with that. “Stop”, “Continue” and “Stop everything” work like on your computer.

A pin you drive from the phone works at the “Careful” level, even if it is allowed more on your computer. If it currently has more rights, stop it first. Looking at finished work, taking it over and writing to the lead only work on your computer.

## Starting a new product from your phone

1. On your computer, open **Phone** and turn on “Accept new products from the phone” under “Security & connection”. You also need remote control, “My product” and answers from the phone. The folder for new products is shown below it. Click “Save”.
2. On your phone, tap “New product” under “Projects”.
3. Write down your idea, or speak it with the microphone on your keyboard. With “Take a photo” and “Choose a picture” you attach up to three photos, for example a sketch.
4. Tap “Send to the computer”.

Your computer creates a project and paints the picture of the product. Nothing is built until you confirm it, on your phone or on your computer. The same agent works on it as on your last product.

If the connection drops, your phone remembers the idea and sends it again as soon as the computer is back. This never creates a second project. It only remembers photos while the app is open. They go to your computer scaled down and without their location, and the agent shows them to its AI provider.

## Looking at changes, pull requests and CI

1. On your computer, open **Connections → Phone** and turn on “Show changes, pull requests and CI on the phone” under “Security & connection”. Click “Save”.
2. On your phone, tap “Changes” under “Projects”.

At the top you see the state of the CI, and if it is red, the end of the log. Below are the open pull requests and the changed files. Tap a file to see the lines. You can't change or merge anything there. The phone only shows the names of files like `.env`, and hides anything else that looks like credentials. Don't rely on this blindly, though: DEVwerft can miss unusual spellings.

## Getting a hint when something is waiting

You don't need the companion app for this, but the free app ntfy from your phone's app store.

1. Open **Waiting for you** and turn on “Also notify my phone” under “Notifications”.
2. Click “Suggest an address” and then “Save notifications”.
3. In the ntfy app, subscribe to exactly this topic. It is the last part of the address.
4. Click “Send a test to my phone”.

Your phone only shows “Something is waiting for you.”, never a project or task. Anyone who knows the address can see when a hint arrives, so keep it to yourself. If you run your own ntfy server, enter its address.

## Consent for AI

Your computer passes what you write on the phone to the agent, and the agent passes it to its AI provider. That's why the app asks before the first message whether this is all right. You can read without agreeing. Under “Privacy and AI” you withdraw your consent and report inappropriate AI answers.

## Security

- The connection is encrypted and goes directly to your computer where possible. If that doesn't work, a relay server of the iroh project passes on the encrypted data. It cannot read along. You can also enter your own.
- Remote control, history, messages, “My product”, new products, pins and changes are off until you turn them on. You can turn each of them off again at any time, and it takes effect immediately.
- Lost your phone? Remove it from the list on your computer. The device is disconnected immediately.
