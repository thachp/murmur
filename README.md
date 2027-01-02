# Crowdhum

Called murmur until the end of 2026. The code, the project's address and what phones say to each other
still use that name, so versions from before and after the change work together.

Prototype of the coordination layer: how a crowd decides what to believe when
some of the people talking are planted. **Not safe for real use.** It has had no
security review.

    cargo run --release -p murmur-app   # the terminal app
    cargo test --release --workspace    # the rules and the network layer
    cargo run --release --bin sim       # the simulated crowd (about a minute)

## Try it

You need two or more computers on the same Wi-Fi. Download the file for each one
from the [releases page](https://github.com/thachp/murmur/releases), open a
terminal in the download folder, and run:

| Computer | Command |
|---|---|
| Windows (PowerShell) | `.\crowdhum-windows.exe --need 2` |
| Mac, Apple chip | `chmod +x crowdhum-mac-apple-silicon && ./crowdhum-mac-apple-silicon --need 2` |
| Mac, Intel chip | `chmod +x crowdhum-mac-intel && ./crowdhum-mac-intel --need 2` |
| Linux | `chmod +x crowdhum-linux && ./crowdhum-linux --need 2` |

The files aren't signed, so Windows and Mac will warn you. On Windows choose
"More info", then "Run anyway". On a Mac, allow it under System Settings,
Privacy & Security. The `.sha256` files let you check a download arrived intact.

Or build it yourself with [Rust](https://rustup.rs):

    git clone https://github.com/thachp/murmur && cd murmur
    cargo run --release -p murmur-app -- --need 2

`--need` is how many people you trust must stand behind something, author
included. Two computers need `--need 2`; the default is 3.

1. It asks for a crowd code. On the first computer type `new`, and on the others type
   the code it shows. Pressing Enter instead joins the open crowd, which anyone can see.
2. Wait for `connected to 1 nearby`. It usually takes a few seconds.
3. Both type `/share`. Check that the code on your screen matches the other
   person's screen, then type `/met 1 Sam`.
4. One types `/warn police 3 4 by the bank`. The other sees it in grey and types
   `/back` plus the code shown. It turns confirmed on both.
5. Type anything without a `/` to message everyone you've met, or `/msg Sam hello`
   for one person.
6. Type `/` for a menu of commands. Arrow keys and Tab pick from it. `/help` lists them all.

If they don't find each other, the Wi-Fi may block it (guest networks often do)
or a firewall may. Start one with `--port 4001`, and the other with
`--connect /ip4/ITS-ADDRESS/tcp/4001`.

Nothing is saved to disk. Closing the app wipes your identity and contacts.

## If you might be searched

- **Ctrl+C** (or `/panic`, or closing the window) wipes everything, clears the screen
  and its scrollback, and exits.
- `/passphrase` sets a passphrase. After that, `/lock` encrypts your messages, contacts,
  names and keys in memory at once. `/autolock 10` does it after 10 minutes without typing.
- While locked you see no alerts, but still pass on other people's messages, and
  release any piece of a meeting spot you hold on time. Five wrong passphrases, or
  typing `panic`, wipe everything.

On Linux, the memory of a running copy was searched after locking. No message, name,
contact, private or public key, passphrase or crowd code was found. This hasn't been
checked on Mac or Windows.

## How the network works

People in the same crowd share a code, passed on in person. Everything on the network depends on it:

- "I'm here" packets look random, vary in length, and use a port that differs per
  crowd. Once connected, a computer sends one only every minute or more.
- Connections are scrambled from the first byte, so nothing names Crowdhum or libp2p.
  Someone without the code can't connect or tell which crowd it is.

In a test with four machines and all traffic recorded, the previous version showed
`_p2p` and other telltale words. This one showed none, and a machine running Crowdhum
without the code found nobody.

Messages hop from peer to peer, strangers included, but strangers can't read them:

- Every message is sealed for the people you've met. When someone backs it, their
  contacts can read it too. That is how it spreads from friend to friend.
- Whoever carries it sees a rounded time, a random-looking block, and at most a
  rough range for how many readers it has (up to 16, 64, 128 or 256). Not the
  author, the readers or the type.
- Messages are sealed to short-lived reading keys. Everyone makes a new one each hour
  and destroys it about 3 hours later, so a recording can't be opened after that,
  even with everything on both computers. Your contact code only delivers new keys.
- Someone who is away for over 2 hours can't be sent anything until they're back.
  What they missed in the last hour is then sent again.
- `shout` sends a warning anyone in range can read, signed with a throwaway key.
- All computers must run the same version. This one can't talk to older ones.

 Peers compare what they hold
on connecting and a few times a minute, so latecomers catch up. Peers that flood are cut off.
The code is in `app/`; the rules in `src/` know nothing about networking.

## What it does

- **Proposals** publish a time and rough area, with the spot encrypted. The key is
  split among holders (e.g. any 3 of 5 open it). Holders get their piece in a
  sealed message, and their computers release it automatically at the reveal time.
  - The organiser isn't needed for the reveal, and their app keeps no key.
  - The proposal doesn't say who the holders are, and pieces go out under throwaway keys.
  - Each phone checks by itself that its piece fits the one key (Feldman's verifiable secret
    sharing). A useless piece is refused and its holder warned. Nobody can be shown a different spot.
  - If the organiser locked nonsense instead of a place, everyone is told once enough pieces are out.
  - Enough holders can meet and open it early, to check for a trap before backing the plan.
  - A holder can withdraw their piece. With 3 of 5, it takes 3 to stop a reveal.
  - The spot shows only if the plan itself is confirmed.
- **Live alerts** are confirmed once 3 people you trust (author included) stand behind them.
- **Unconfirmed warnings** ("police here") show in grey, labelled, with no buzz.
  They show only a fixed hazard type and map square. The free-text note stays
  hidden until confirmed, so it can't be used to smuggle in "run to X". At most 3
  show at once, contacts' warnings first.
- **Strangers' unconfirmed warnings take turns by the phone next to you that brought them**: the first from each, then the
  second. So one phone sending many false ones can't keep someone else's off the screen, or fill up the phones around.
- **"Go here" messages** are invisible until confirmed.
- **Echoes:** when your phone confirms something, it tells people who trust you,
  so confirmation can travel from group to group.
- **Clearing:** swipe a warning left on a phone to take it off your own screen. It comes back if it's
  confirmed later.
- **Expiry:** alerts go after 20 minutes, however often they're backed, plans 6 hours after the start.
- **One person, one vote:** someone with a new code replaces their old one, if you say it's the same
  person. You can remove anyone, and their votes stop counting.

## Simulation results

Average share of the honest crowd shown an alert. 40 random crowds of 200 in
groups of 10, each person knowing about 4 people outside their group. "Moles"
are plants trusted by one whole group. They and one outsider each control 30 fake keys.

| Rule | Real alert | Real, within 100 m | Outsider's lie | 2 moles' lie | 3 moles' lie |
|---|---|---|---|---|---|
| Any 3 keys | 76% | 96% | 81% | 74% | 74% |
| 3 people I've met, no echoes | 10% | 43% | 0% | 0% | 3% |
| **3 people I've met, plus echoes (default)** | 46% | 74% | 0% | 0% | 4% |
| 3 trusted, 2 vouches make a stranger trusted | 76% | 95% | 0% | 73% | 73% |
| 3 trusted, 3 vouches make a stranger trusted | 68% | 88% | 0% | 0% | 58% |

Default rule, same crowds. "On screen" includes grey, unconfirmed warnings:

| Message | Confirmed | On screen | On screen, within 100 m |
|---|---|---|---|
| Real warning | 46% | 76% | 96% |
| Real warning while an outsider sends 30 fakes | 38% | 55% | 91% |
| Outsider's fake warning | 0% | 81% | 98% |
| Outsider's fake "go here" | 0% | 0% | 0% |

These were measured before messages were sealed. "Confirmed" still applies.
"On screen" now applies to `shout`; a private `warn` shows only to friends, and to their friends once backed.

The spam row uses different random crowds, so small gaps in "confirmed" are noise.

If each person holding a secret has this chance of being seized, phone unlocked,
before the reveal (20,000 runs):

| Chance | Organiser alone: lost / police get it | 3 of 5: lost / police get it |
|---|---|---|
| 10% | 10% / 10% | 1% / 1% |
| 20% | 20% / 20% | 6% / 6% |
| 30% | 30% / 30% | 16% / 16% |
| 50% | 50% / 50% | 49% / 49% |

This assumes seizures are independent. Five holders who march together can be
seized together. It also leaves out the organiser, who may be made to talk.

Full output, including sparser and denser friendships, is in `results.txt`.
With about 8 outside contacts, the default reaches 63%, but 3 moles reach 32%.
The crowd layout, friendships and 40% confirm rate are made-up assumptions.
Use the table to compare rules, not to predict a real protest.

## Bluetooth

Mac, Windows and iPhone, and new. Type `/bluetooth on` on both computers. They then
connect without any shared network, usually within 10 to 30 metres. The same
crowd code and sealed messages apply. A computer with both Wi-Fi and Bluetooth on
passes messages between the two, even ones it can't read.

- It's slow: a few messages a second at best. Warnings and chat are fine.
- On a Mac, use the Terminal app and allow it to use Bluetooth when asked. Some
  other terminals can't ask, and the Mac will close Crowdhum instead.
- Bluetooth names come from the crowd code and look random, but **anyone nearby can
  still see that your computer has Bluetooth on, follow its signal, and maybe read the
  computer's own name**, which often contains yours. Rename it first.
- The open crowd always uses the same names, so anyone can recognise it.

It has carried chat between a real Mac and a real Windows laptop. If nothing gets through, `/bluetooth
status` says how it's doing. `cargo run --release -p bt-test` checks the
real radios of two computers without Crowdhum.

## Plans

`/plan` asks one question at a time: what, roughly where, when, the exact place, and
who holds a piece of its key. Each holder gets their piece privately. Just over half
of them are needed to unlock the place, which happens by itself, 30 minutes before the
start unless you choose otherwise. After sending, the organiser's computer no longer
holds the exact place, except for any piece they kept.

## Starting over

Every time Crowdhum starts, you're a new person. `/burn yes` does the same without
leaving: it forgets everyone and everything, and tells the people you'd met to stop
trusting the old you. Use one crowd, and one identity, per group.

Crowdhum then goes quiet for about 20 minutes, with the network and Bluetooth off, so
nobody sees one person leave as another arrives. Until it's over **no warnings reach
you**, and you can't send any. `/burn back` ends it early. `/burn now` skips it.

The phone apps differ here. In everyday mode they come back after being closed as the same person, with the same
people, crowd and messages. Those are kept in one encrypted file, whose key is in the phone's own safe, so a copy of
the file is useless elsewhere. But whoever can open your phone can open the app, unless you set a lock. Messages are
still erased after 3 hours; if the app is closed by then, that happens when it's next opened. In high-risk mode
nothing is kept without a lock, and switching to it erases the file.

## One scan for two

On phones in everyday mode, one scan is enough. The code on the screen also holds the name you chose, if any, a
secret made for that code, and a few bytes of a hash of the crowd's code. Whoever scans it can use the secret to ask your phone to add
them too, and tell it their name. You still have to say yes: the secret only shows that they saw your screen, and
someone could photograph it from afar. It's good for half an hour. If two people ask under the same name, neither is
added. If the scanner is in another crowd, their phone says so at once. In high-risk mode, and on laptops, the code
holds nothing but your contact code, nothing is sent back, and both of you have to scan.

## Holding phones together

In everyday mode, two people can also meet by opening **Meet someone** and holding their phones together. The phones
talk straight over Bluetooth and never pass these messages on. Bluetooth can't tell exactly how close a phone is, so people
decide: both screens show three pictures, made from what both phones sent. Each phone first sends a hash of its part and shows it
only once it has the other's, so someone in between has to guess the pictures: 1 in 32,768, and at most 30 tries each time.
Only after you say they're the same does your phone tell them your name and code, which can't be changed by then. Both of
you have to say so. High-risk mode only scans codes.

## Finding each other

In everyday mode, **Find someone** in the + menu, or **Find** next to their name, asks whether you may find them. If they say yes, an arrow shows
which way to walk, for at most 20 minutes, and either of you can stop it at any time. For that their phone sends where it is,
sealed for you alone, while they have Crowdhum open. It's as exact as the phones' GPS, so often 5 to 20 meters off, and more
indoors. Close by, the screen shows warmer or colder instead. That goes by how strong their
Bluetooth comes in, so it only works within its reach, and walls and metal shelves get in the way. The question
and the answer travel like private messages and carry a one-time secret. With that, the two phones recognise each other on their
own direct connection, in a way that someone in between can't repeat. Nobody else learns that one of you is looking
for the other. In high-risk mode it's off, and questions aren't shown.

## Staying together

In everyday mode, **Stay together** next to someone's name asks them, and once they say yes, both phones give an alert after about
4 minutes without a sign of the other. It says nothing about where anyone is. A direct Bluetooth connection is sign enough; without one,
each phone sends a short private message every 45 seconds, which other people's phones pass on. It ends after 12 hours, when either
stops it, or when the app is closed for good. It's a guess, not a promise: with no direct connection and both iPhones asleep in a pocket,
the signs can stop although you're close, so the alert says you *may* have lost them. Both need a version that has this.

## Signal with your screen

In everyday mode, **Signal with my screen** in the + menu fills the screen with one color and one big word: HELP, HURT, I'M OK, I'M HERE or LOVE.
It's as bright as the phone allows and pulses slowly, as fast flashing can set off a seizure. Nothing is sent, so it also works alone.

## Where you parked

In everyday mode, **Save where I parked** in the + menu keeps your place, a note such as the level, and a photo of
the sign. They're encrypted with everything else on the phone and go nowhere until you share them. Sharing sends the photo
and a private message that ends in `geo:` and the place, which older versions show as it is. Whoever gets it can save it on their own map.
**Find my car** then points the way back with an arrow. In high-risk mode none of this shows.

## Pins

"Share something nice" in the + menu opens the camera with a text box on the same screen, and pins what you share where you
are. Holding a place on the map offers it too, next to a warning. Share a photo, a few words like "Best peaches, $4", or both.
No videos. Pins are round, never buzz and can't be confirmed, so nobody takes one for a warning. They're off in high-risk
mode, as they show where you were. With Public on, you pick who sees each
one. With it off, they go to people you've met:

- **People you've met** (blue, with your name). Sealed like a message to all of them, so phones that pass it on can't read it.
  Works with the public chat off. The photo can be as large as in the chat.
  It also shows as a small card in the chat with everyone you've met, with a dot until you look, but no buzz.
- **Everyone nearby** (lilac, strangers too). Goes with the public chat. Your name isn't on it, but it's signed with the same
  passing key as your public messages. Anyone can tell that "Guest K7QJ" wrote both for up to 3 hours, and roughly where you
  were if you pinned the place you were at. A photo can show more. Photos are at most 14 KB, as every phone around carries
  them, and go after everything else. One name can add 2 pins a minute and have 5 at once. Nobody checks what's in them, but
  you can hide everything from whoever made one.

Tap a pin for its page: the whole photo, reactions and comments. Whoever can see the pin can react and comment, and nobody
gets a buzz. On a blue pin that goes to everyone you've met, with your name. Friends of theirs you haven't met don't see
what you say. On a lilac pin you're a guest, and comments count toward the 5 public messages a minute. You can hide any
comment. They go when the pin does.

A pin can't be taken back, but you can hide any on your own phone. It's erased after 3 hours, and reaches those who come near
later for the first hour. Laptops and older versions pass pins on without showing them on a map.

## Chat

Only people you've met can read your messages. They don't spread to friends of
friends, and can't be confirmed. In everyday mode, one soft buzz tells you who wrote, not what, unless you turn
that off. In high-risk mode they make no sound. A message is delivered to
people who are connected within about an hour, and erased after 3 hours. The other
person can still copy or photograph it.

The phone apps show **Delivered** under a message once it has arrived: the other phone sends back a small sealed
note that only you can read, after the message was opened there. A locked phone doesn't, nor do versions from
before this, so "Sent" can also mean that. It says nothing about whether anyone has looked. Public messages have no such mark.

The phone apps also have a **public chat**, for people you haven't met. It's off, and not shown in the chat, until you
turn it on in Settings, and that counts for all your crowds. While it's off you don't see those messages and can't write
any, but your phone still passes them on for others, and warnings reach you as always.

- Anyone in the crowd can read it and write in it. In the open crowd, that's anyone with Crowdhum.
- Your messages there aren't tied to you. They're signed with a passing key, shown to others as
  a name like "Guest K7QJ", that changes after 3 hours. Nobody can choose their name, so nobody can pose as a friend.
- Before a public message or a pin for everyone goes out, the phone solves a small puzzle, for about a second. Others ignore
  what comes without it. Someone who sends thousands pays for each, whatever names they use. A strong computer is
  much faster at it than a phone, so this slows spam down rather than stopping it. Warnings never wait for a puzzle.
- One name can write 5 messages a minute, and you can hide a name. When space runs out, the phone next to
  you that brought the most makes room first, however many names it uses. Public messages have their
  own small space on each phone and go last, so they can't hold up warnings.
- It's off in high-risk mode, as a stranger could write "run to X" there. Laptops and older versions pass
  it on without showing it.

From there you can start your own crowd, or join one with a code, without closing the app: tap the menu at the top, then
"Start or join a crowd". Others can only reach you there once they've joined the same crowd.

**Several crowds.** A phone can be in up to three at once, say people nearby, your family and a hiking club.
Switch at the top of the screen; everything below it, and everything you send, belongs to the crowd picked there.
- Each crowd has its own messages, warnings, plans and connections, and nothing passes from one to another.
  You're the same person in all of them, with the same people you've met.
- A number shows unread messages in the other crowds, and a triangle a new warning there. The phone alerts you for all of them.
- Leaving a crowd erases its messages from your phone. If it's the only one, you're back with people nearby and they come along.
- **It can be noticed.** A phone announces all its crowds from the same Bluetooth address. Someone who is in two of
  them can tell it's the same phone, and anyone recording can see it's in several, though not which.
  High-risk mode therefore keeps only the crowd on screen.
- Each crowd gets fewer Bluetooth connections (6 with one, 4 each with two, 3 each with three), and it takes more battery.
- The laptop app is in one crowd at a time.

To leave, tap the menu at the top, then "Leave this crowd" (not in high-risk mode). On an iPhone, someone who connects by
Bluetooth can still find the crowd's random-looking name until the app is closed.

Hold a message to reply to it; your answer shows who and what it's about, under the name each person
knows them by. Versions from before replies don't show them.

Above Reply are six small **reactions**. You have one per message: tap it again to take it back. It goes to whoever
the message was for, sealed in the same way, and never buzzes or marks anything as new. Plans take them too, seen by
everyone you've met for as long as the plan is there, but only **Back this plan** counts toward confirming it. Warnings have
none, as a thumbs up there could be taken for a confirmation. In the public chat only a count shows. Don't read much into it: one phone can
react under many names. Public reactions have a small space of their own and go after everything else, and
one phone can't have more than about one every two seconds passed on. Versions from before reactions don't show them.

**Photos** can be sent from the phone apps to people you've met, never in the public chat:

- They're made small, about 25 KB, and cut into pieces that look like any other message to whoever carries them.
  Next to each other that takes about 15 seconds; in a crowd it can take longer. Warnings go first.
- Only the picture itself is sent. Where and when it was taken, the phone's model and any small preview
  are removed before sending, and again when it arrives. **What's in the picture still shows**: faces, street
  signs, the view from a window.
- One taken with Crowdhum isn't saved to your photos. Like messages, photos are erased after 3 hours, but the
  other person can still copy one.
- Laptops and versions from before photos pass them on without showing them.

**Saying a plan**: the mic on the form fills in what, when and where from one sentence, like "watch the fireworks
by the river at 9, meet under the clock tower". It's worked out on the phone, in English, and nothing goes out until you've
checked it and tapped Send. With only one place in the sentence, that's the exact one, which stays hidden. Roughly where is
optional. Outside high-risk mode the phones that help show the place are picked for you, up to four people in reach.

**Help**, in the menu, starts with everything Crowdhum may use on your phone, such as Bluetooth and location: a check when
it's on, or a button to turn it on, and what it's for. An iPhone doesn't tell apps whether the local network is allowed, so there
it only offers to open Settings.

**Quick messages** sit above the message box while it's empty: "I'm OK" and "On my way" go out with one tap, to
whoever's chat is open. "Meet back here" sends exactly where you are, so it asks first; the others get an arrow to the
spot. All three only go to people you've met, never to Public, and "Meet back here" isn't offered in high-risk mode.
Older versions show the message with the place as a parking spot, and laptops as plain numbers.

**Short videos** work the same way: 5 seconds with sound, recorded in Crowdhum or chosen on the phone, only to people
you've met. They're small and a little blurry, at most 72 KB, which takes about 40 seconds by Bluetooth with the other
phone next to you. Everything in the file that isn't picture or sound is removed on both ends. **The sound can give you
away too**: voices, announcements, a passing train. They're played from memory and never saved on the phone unencrypted,
except for the moment it takes to make a new one small.

**Voice messages**: hold the microphone in a chat, speak for up to 30 seconds and let go to send, or slide left to cancel. A
single tap still writes your words down instead. They only go to people you've met, are at most 72 KB and usually far less,
and quiet speech is made louder. They play from memory and are never saved on the phone unencrypted, except for the moment it
takes to make a new one small. In high-risk mode a phone on silent doesn't play them out loud. **A voice can be recognized**, and so
can what's heard behind it. Older versions can't show them, and laptops only say that there is one.

Hashtags like `#food` can be tapped to see only the messages with them. They're just text, found on your own phone.

## Trying it alone

"Try it alone, with pretend friends" on the first screen starts a demo for one phone. Three pretend friends and a stranger write, warn,
plan, answer, confirm what you warn about, and walk over when you look for them. They run inside your phone on a pretend radio, so
it's the real app, but nobody else is reached and nothing is saved except a street map. A blue bar says it's a demo until you end it.

## Rules, reports and rude words

The phone apps ask everyone to agree to a few rules before they start. They're under About too.

**Report** is in the menu of a message, pin, comment or warning from someone else, in everyday mode. There's no server to report to, so it
opens an email to the makers, with the text and the passing name in it, and nothing goes out unless you send it. A stranger is also hidden
right away. The makers can't take anything back from other phones.

**Hide this warning**, in the same menu, takes a warning off your phone for good. Swiping it away and tapping Clear does too, but then it
comes back once it's confirmed. Nobody can hide everything from whoever sent one to everyone: each is signed with a key of its own, so
that it can't be tied to a person. Reporting a stranger's warning therefore hides only that one.

In the public chat, on lilac pins and their comments, and in warnings from people you haven't met, each phone covers up slurs and the strongest swearing with stars, in a few
languages. It's a short list and easy to get around. Nothing is held back, so that "s***, fire!" still gets through. What
people you've met write is left as it is.

## Licenses

About has a Licenses page on both phones, with the license of everything the apps are made from. Run
`python3 licenses/make.py` after adding or updating a part. It collects the texts into
`ios/Murmur/Licenses/licenses.json`, which both apps read, and stops if one has no license. Map, voice and font
licenses are listed by hand in that script, as are the few texts in `licenses/texts` that don't come with their part.

## Known gaps

- **Hiding has limits.** Anyone with the crowd code, including a plant, can see the
  network address of everyone in that crowd. The open crowd hides nothing from anyone running Crowdhum.
- Someone watching the whole network can't see it is Crowdhum by name, but can still
  notice computers sending random-looking packets to everyone and talking directly
  to each other. That pattern is unusual and could be singled out.
- A leaked crowd code can't be changed. Start a new crowd.
- Direct neighbours can often tell which messages started with you.
- Same network or Bluetooth range only. No Tor. The [iPhone app](ios/README.md) is brand new and
  needs Bluetooth to find people. The [Android app](android/README.md) is newer still.
- Someone can join under many network addresses to get around the flood limit.
- Grey warnings can still steer people: fake "police" squares on three sides
  push a crowd towards the fourth. The app must make clear they may be false.
- "Nearby" is not enforced. Trusted people are counted wherever they are.
- Any 3 of 5 holders can also leak the spot early, and the organiser still knows it.
- An organiser can still give the same piece to several people, or none to some, so that too few
  are out. And they can lock a real but bad place. Holders only find out by opening it early together.
- Clocks: a phone set to the wrong time could release its piece too soon.
- Within one identity, votes show who acts together. Burning it breaks the link, but costs
  you your contacts. A phone gives itself a new Bluetooth address during the quiet time;
  a laptop may keep its own, and your network address usually stays the same.
- Burning tells the contacts in range, but not those out of range, nor strangers who
  have seen the old identity. Someone watching you in person still sees it's you.
- An unlocked laptop shows everything. Locking only helps if you do it in time.
- While locked, memory still holds the key that lets a computer into the crowd's
  network, any spot piece you hold (useless alone), and who you're connected to.
- Text you paste, such as a contact code and name, can linger in memory after locking,
  up to about 1,000 characters. Typed text doesn't. Leaving Crowdhum clears it.
- Putting a computer to sleep or hibernating can write memory to disk. Use full-disk
  encryption, and exit Crowdhum first. Some terminals also save what they showed.
- The download itself, and your terminal's command history, show that you have Crowdhum.
- Whoever holds a seized, unlocked computer can read what's on it, and open traffic
  recorded in about the last 3 hours. Older recordings can't be opened (see below).
  Key pieces for meeting spots are the exception: anyone who gets the plan can open those.
- A plant who was trusted by one person can read, and leak, all that person's contacts back.
- Relays can't tell spam from real sealed messages, so filling their storage is easier than before.
- The sealing is built from standard parts, but the design is new and unreviewed.
- Someone who meets you as two different people gets two votes. Only add faces you'd recognise.
- Someone with many devices, or many network addresses, can still flood the public chat. Nobody checks what's
  said there. Four letters of a name can also be matched by trying long enough.
- Jamming and spam are barely handled: there is only a cap on strangers' items.
