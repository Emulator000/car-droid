# Car Droid manual

Car Droid puts your Android phone's apps on your car's screen: any app, the web, and the streaming
services you pay for. This page explains how to install it and how to use it, step by step.

> **Safety first.** Car Droid is for passengers and for when the car is parked. The driver must
> never watch the screen while driving. Video pauses by itself while the car moves.

## What you need

- An **Android phone** (Android 11 or newer).
- A car with **Android Auto** and a touchscreen: over a USB cable or wireless, built in or through
  a wireless adapter.
- For the full-screen way (below): a **supported wireless Android Auto key** (today the
  smartBox) and a **computer** (Linux, Windows or macOS) to set the key up once.

## Two ways to use Car Droid

| | **Full screen, with a Car Droid key** | **Inside Android Auto, nothing to flash** |
| --- | --- | --- |
| What you see | Car Droid takes the car's whole screen | Car Droid opens among Android Auto's apps, in its map area |
| What it needs | A supported key, set up once with Car Droid Flasher | Only the phone app, any car with Android Auto (USB or wireless) |
| Android Auto | One tap away | Always around it |

You can start with the second way and move to the first later, or use both: with a key, a
setting lets you choose to see Car Droid inside Android Auto instead.

## Install the app (both ways)

1. On the phone, download the Car Droid **APK** from the project's **Releases** page and open it.
   If Android asks, allow your browser or file manager to install apps.
2. Open **Car Droid**. A short guide shows one step at a time; tap each step's button:
   1. **Accept the safety terms.**
   2. **Allow notifications** and **the local network.**
   3. **Turn on developer options**: in *About phone* (*Software information* on Samsung) tap
      *Build number* seven times, then come back.
   4. **Pair wireless debugging**, once only, **at home on your normal Wi-Fi** (not in the car).
      Tap *Start pairing*. In Android's *Wireless debugging* screen tap *Pair device with pairing
      code*, then type the six digits into Car Droid's notification.
   5. **Start the helper.** It lets the car show your apps and take the car's touches. If it stops
      (the phone plugged into the car, an update), Car Droid starts it again by itself, without
      Wi-Fi. After a phone restart it comes back by itself as soon as the phone is on your home Wi-Fi
      or a Car Droid key's Wi-Fi.
   6. **Car Droid among Android Auto's apps** (or a Car Droid key): see the two ways below.
3. Car Droid asks once whether **passengers may watch while the car moves** (inside Android Auto).
   Say no unless only passengers will use it; you can change it later in Settings.

## Way 1: full screen with a Car Droid key

### Set up the key (once, on a computer)

1. Download **Car Droid Flasher** for your computer (Linux, Windows, or macOS for Apple silicon
   or Intel) from the **Releases** page and unpack it.
2. Allow it to reach the key over USB, once:
   - **Linux** (it asks for your password):
     ```sh
     sudo cp udev/71-allwinner-fel.rules /etc/udev/rules.d/
     sudo udevadm control --reload
     ```
   - **Windows**: Windows needs the WinUSB driver for the key in recovery mode. Put the key in
     recovery mode (step 3.2 below shows how), then run [Zadig](https://zadig.akeo.ie): Options >
     List All Devices, pick the device with USB ID **1F3A EFE8**, choose WinUSB, Install Driver.
     The flasher's README.txt has the details, and the flasher tells you when the driver is
     missing. If Windows warns about an unknown publisher: More info > Run anyway.
   - **macOS**: nothing to install. Move *Car Droid Flasher* to Applications and open it the first
     time with a right click > Open (it is not notarised by Apple).
3. Open **Car Droid Flasher** and follow its steps:
   1. **Your key**: choose your key.
   2. **Recovery mode**: hold the **white button on the side of the key, by the antenna**, while
      you plug it into the computer. Let go once it is in, and keep the key still.
   3. **Backup**: the flasher saves a full copy of your key first (in `~/CarDroid/backups/`, on
      Windows in your user folder's `CarDroid\backups`). Keep
      it: it is your way back to the original.
   4. **Build**, then **Review**: it shows what will change.
   5. **Flash**: keep the key plugged in and still until the end.
   6. **Done**: unplug the key.

To go back to the original software at any time: **Restore a backup** in the flasher.

### In the car

1. Plug the key into the car's USB port and connect the phone with **wireless Android Auto** as
   usual. The first time, Car Droid on the phone pairs with the key by itself.
2. Android Auto starts as with the original key: the key passes it to the car unchanged.
3. For Car Droid full screen, tap **Show on the car** in the phone app, or tap **Car Droid** among
   Android Auto's apps (after *Show Car Droid in Android Auto*, below). Hold the screen's corner
   or the car's Home key to go back to Android Auto; it also comes back by itself when the car
   moves (unless passenger mode is on).

## Way 2: inside Android Auto (no key to flash)

Works on any car with Android Auto, with a USB cable or wireless. Android Auto only lists apps it
believes come from Google Play. Car Droid does this for you:

1. In Car Droid on the phone, open **Settings → Show**, and on **Car Droid in Android Auto's
   apps** tap **Set up**.
2. Android's installer opens: tap **Update**. If Google Play Protect asks, you may let it scan the
   app or install without scanning.
3. Some phones need it twice: if Car Droid says so, tap **Set up** again, allow Car Droid to
   install apps when Android asks, come back and tap **Set up** once more, then **Update**.
4. Connect the phone to the car (cable or wireless). **Car Droid** now appears among Android
   Auto's apps. If it does not, restart the phone once.

You do **not** need Android Auto's "Unknown sources" developer setting.

## Using Car Droid in the car

- **The launcher** shows your apps, the web, and a **Watch** panel with the streaming services
  (for passengers only). Tap to open; drag to scroll. Where the screen is wide enough it lies in
  two halves, each scrolling on its own: the search, **Continue** (the apps you opened) and
  **Watch** on one side, your apps on the other; elsewhere, one column. **Home screen** in Car
  Droid's settings chooses: *Automatic*, *Side by side* or *One column*.
- **The rail** sits where Android Auto keeps its own bar on your car: along the bottom on screens
  like 800x480, on the driver's side on wide ones. It has **Home**, **Back**, the apps you opened
  (tap to bring one back), **split screen** (two apps side by side), **floating window**, **full
  screen**, the phone's **recent calls**, and **Car Droid's settings** (the gear). Apps fill the rest of the
  screen. When they do not all fit (a short screen, many apps open), an arrow at the end of the
  rail shows there is more: tap it to scroll, or drag the rail. Inside Android Auto a swipe scrolls
  the rail after a tap on its arrow, until you tap something else (Android Auto does not tell
  where a swipe starts).
- **Apps made for an upright phone** use the whole width of their place on the car, as on a tablet;
  many then show a wider layout of their own. If one looks wrong that way, turn off **Apps fill the
  screen** in Car Droid's settings on the car and open the app again: it stays upright and narrow.
  Games always keep their own shape. This needs Android 14 or newer on the phone; on older ones
  such apps stay upright and narrow.
- **Layouts**: go Home from a split screen and the launcher offers it under **Layouts**, its two
  apps at their sizes: tap **Save**. A tap on a saved layout opens both apps again, on the same
  sides and at the same sizes, whether they were open or not; the X removes it. Car Droid keeps
  up to four (a fifth takes the oldest one's place). A layout opens the apps, not what played in
  them. In Car Droid's settings, **When Car Droid opens on the car** can open one by itself.
- **Split screen sizes**: tap the grip between the two apps and two arrows appear beside it; each
  tap on an arrow moves the grip a tenth of the screen that way, as far as each app keeps a usable
  width. The arrows go away after a few seconds, or as soon as you touch anything else. With a Car
  Droid key you can also drag the grip (inside Android Auto a drag does not reach Car Droid with
  its starting point, so there you use the arrows). Car Droid remembers the size for your next
  splits; tapping the other app on the rail swaps the sides, and each app keeps its width.
- **The floating window**: tap the bar above it to move it to the next corner (your side at the
  bottom and at the top, then the other side), or drag it with a Car Droid key. The rail's
  floating window button puts it back beside the other app. When the app under it goes full
  screen (a video's own full-screen button, or the rail's), the floating window stays over it,
  for navigation over a passenger's film.
- **Full screen** hides the rail; Back (the car's, or the round arrow inside Android Auto) brings
  it back. In a split both apps stay side by side over the whole screen, navigation beside a
  passenger's film. To watch the film alone, leave split screen first and tap the film on the
  rail, then full screen. When an app went full screen by itself (a video's or a song's own
  full-screen player), Back brings the rail back at once. A player that stays open then closes
  with its own arrow or swipe; the rail's full screen button makes it full screen again.
- **Back** goes to the app you touched last. An app that is playing (music, a podcast) stays on
  the car even when Back would close it, as on its first screen: it stays open and plays on. One
  that closes itself all the same opens again, and from then on Back only leaves its full screen.
- **Navigation apps that also run in Android Auto**: while Android Auto runs one, some show only
  their list of turns on the phone, and so on the car through Car Droid (Waze does). To have its
  map in Car Droid, hide the app in Android Auto's settings (*Customize launcher*).
- **Android Auto's map** (with *Android Auto's map in the launcher* on): alone it is Android Auto's
  full map, at its own size. Beside another app or floating, it is Android Auto's small card, as
  in Android Auto's own split: it does not drag, and a touch opens the full map. The split button
  puts it back beside the other app.
- **Back to Android Auto** (full screen way): the Android Auto button on the rail, or hold the
  corner of the car's screen.
- **The steering wheel** (full screen way): its media buttons (next, previous, play and pause)
  control what plays on the phone, its Back key goes back in the app in front, and its voice and
  phone buttons start the assistant and answer or end calls as in Android Auto (with the key
  flashed by Car Droid Flasher 0.1.15 or newer).
- **After a drive** (full screen way): the apps on the car stay through a short stop. Five minutes
  after the key leaves (the car switched off, the key unplugged) they close, as when you turn Car
  Droid off.
- **Inside Android Auto:** the rail is slimmer (Android Auto shows the time, signal and battery).
  The small round arrow at the top right is **Back**. Android Auto's split layout works: Car Droid
  fits its half, and the apps on screen stay there and keep playing when you switch between
  Android Auto's layouts. Where the half is too narrow for two apps, the one in front shows alone
  and the split comes back with the whole area. For Android Auto's own map, tap **Maps** in its bar.
- **Recent apps on the phone**: while Car Droid is on the car, it and the apps it opened there stay
  out of the phone's recent apps, as Android Auto does, so a swipe or *Close all* cannot close
  them by mistake.
- **One app, two screens**: opening on the phone an app that runs on the car (or on the car one
  that runs on the phone) moves it there, and it restarts once so its text and layout fit that
  screen; it comes back where it was, as after Android's own restart.
- **Streaming services**: sign in once on the phone, in Car Droid's **Streaming accounts**.
  Being signed in to Chrome on the phone means being signed in on the car.

## Settings

Open Car Droid on the phone, then **Settings → Show**. On the car, the rail's gear opens Car Droid's
own settings in the launcher's place, with what makes sense from the car's seat: the home screen's
layout, the layout to open at start, whether apps fill the screen, checking for updates (updating
stays on the phone), passenger use inside Android Auto (it turns off there, and on only on the
phone), and with a Car Droid key also sound and picture (with a step shorter or longer at each tap),
performance mode, Android Auto's map in the launcher and *Inside Android Auto*. **Phone settings**
there opens the phone's own settings on the car; Home or Back goes back to the launcher.

| Setting | What it does |
| --- | --- |
| **Home screen on the car** | How the car launcher lies: *Automatic* (two halves where the screen is wide enough), *Side by side* or *One column*. |
| **When Car Droid opens on the car** | Start on the launcher (the default) or with one of your saved **Layouts**: its two apps open by themselves, side by side, when Car Droid comes on the car. With a key, after you choose Car Droid on the car. |
| **Apps fill the screen** (on the car, Android 14 and newer) | Apps made only for an upright phone use their whole place on the car instead of a narrow strip (on by default; games keep their own shape). Takes effect the next time an app opens on the car. |
| **Performance mode** | Smoother, sharper picture at the car's full frame rate. Uses more battery and warms the phone. |
| **Sound and picture** | How long Car Droid's picture waits for its sound while something plays (0 to 800 ms, 500 to start with). Many cars play sound a little after the picture: raise it if voices come after the lips move, lower it if they come before. It takes effect at once. |
| **Passenger use** | Whether the picture keeps playing while the car moves, inside Android Auto. Only for passengers. |
| **Car Droid in Android Auto's apps** | Puts Car Droid among Android Auto's apps (Way 2). |
| **Inside Android Auto, also with a Car Droid key** | With a key, open Car Droid inside Android Auto instead of full screen. |
| **Android Auto's map in the launcher** | Shows Android Auto's map beside your apps (on by default; uses more battery). |
| **Check for updates** | Each time Car Droid starts, and every 15 minutes at most while it runs, asks GitHub for its latest release and offers a newer one on the main screen (**Check now** asks at once); **Update** downloads it, checks it and opens Android's installer, and Car Droid stays among Android Auto's apps (on by default). |
| **Start the helper without a PC** | Pairs wireless debugging again, if the helper stopped working. |

## Languages

Car Droid speaks English, Arabic, Chinese (Simplified), French, German, Italian, Japanese,
Portuguese (Brazil) and Spanish, on the phone and on the car's screen. It follows the phone's
language; on Android 13 and newer you can pick another one for Car Droid alone in Android's
settings (*Apps* → *Car Droid* → *Language*). In Arabic Car Droid reads right to left, and the rail
stays on the driver's side.

## Before a drive

On the phone, Car Droid's **Details** show **Helper: running**, and Car Droid is on (not "Car
Droid is off"). That's all: unplugging the phone, Wi-Fi changes and the car's USB are handled.

## Updates

- **The app**: install the new APK from the Releases page over the old one. If Car Droid then
  disappears from Android Auto's apps, a notification says so: tap it, then **Update**.
- **The key**: open Car Droid Flasher again, put the key in recovery mode, and flash. Your backup
  stays the way back to the original.

## If something is wrong

| Problem | What to do |
| --- | --- |
| "The helper is not running" | Wait a few seconds: Car Droid starts it again by itself (plugging the phone in or out of a USB port stops it for a moment). After a phone restart it needs the phone on your home Wi-Fi or a Car Droid key's Wi-Fi once; then it starts by itself. |
| The sound comes after the picture (or before) | Settings → **Sound and picture**: raise it if the sound is late, lower it if it is early. |
| Car Droid is not among Android Auto's apps | Settings → **Car Droid in Android Auto's apps** → **Set up**, then **Update**; restart the phone if it is still missing. |
| "Paused while the car moves" | Normal while driving. It resumes when the car stops. |
| Car Droid's picture is frozen inside Android Auto | Tap **Maps** in Android Auto's bar, then **Car Droid** again. |
| A streaming app shows black video | Some apps protect their video on other screens; open the service from the **Watch** panel instead. Netflix does not play on the car. |
| The flasher does not find the key | Check the USB rule on Linux or the WinUSB driver on Windows (step 2 of the key setup) and try recovery mode again: hold the button *while* plugging in. |
| Android Auto shows Car Droid's card instead of the map | Tap **Maps** in Android Auto's bar. |
