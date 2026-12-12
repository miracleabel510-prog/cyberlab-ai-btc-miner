# CyberLab AI BTC Miner: user guide

This guide is for people using the app on Windows 10 or 11. It covers
installing, setting up a miner, mining by hand, Smart Mining, ASICs and the
safety limits.

## What your computer can mine

| Your hardware | Coins | Miner program |
| --- | --- | --- |
| Any modern processor (CPU) | Monero (XMR) | XMRig |
| NVIDIA graphics card, 4 GB of memory or more | Ravencoin (RVN), Ethereum Classic (ETC), Ergo (ERG) | T-Rex |
| AMD graphics card, 4 GB of memory or more | Ravencoin, Ethereum Classic, Ergo | TeamRedMiner |
| Bitcoin, Litecoin, Dogecoin or Zcash ASIC on your network | (the ASIC mines by itself) | its own firmware; the app monitors it |

Intel graphics (such as "Intel HD Graphics") cannot mine these coins. The
**Hardware** page says, for every device, whether it can be used.

Be realistic about earnings: on most home computers, mining earns less than
the electricity it uses. The **Smart Mining** page shows the net result
before you start, and the app can stop by itself when mining loses money.

## 1. Install

Download the installer from the project's GitHub Releases page. Before
running it, check it is the file that was published:

```powershell
Get-FileHash .\CyberLab*.exe -Algorithm SHA256
```

Compare the result with `SHA256SUMS.txt` on the same release page. If the
installer is not code-signed, Windows SmartScreen will say the publisher is
unknown; choose **More info → Run anyway** only if the hash matched.

The app installs for your Windows account only and needs no administrator
rights. It never starts with Windows.

## 2. Get a miner program

The app never downloads programs. Get the one for your hardware from its
official releases page and note the SHA-256 published there:

* XMRig: github.com/xmrig/xmrig
* T-Rex: github.com/trexminer/T-Rex
* TeamRedMiner: github.com/todxx/teamredminer

Unzip it into a folder of its own, for example `C:\Miners\t-rex`. Your
antivirus will probably flag it as a "coin miner" or "potentially unwanted
application"; that happens to every miner. Allow it only for a copy you
downloaded yourself from the official page and whose hash you checked.

Each miner keeps a small developer fee: XMRig 1%, T-Rex 1% (2% on Ergo),
TeamRedMiner 2% (1% on Ethereum Classic). The app shows the fee and includes
it in every estimate.

## 3. Trust it in Settings

1. Open **Settings → Mining programs**.
2. In the card for your miner, enter the full path, for example
   `C:\Miners\t-rex\t-rex.exe`, and press **Inspect**.
3. Compare the SHA-256 shown with the one from the releases page.
4. Press **Trust this file**.

From now on, the app checks the file's hash every time it starts the miner,
and refuses to run it if the file has changed.

While you are in Settings:

* Turn on **Allow experimental integrations** (all coins are experimental for
  now).
* Enter your **electricity price** and the **power** your computer draws
  while mining (CPU and GPU separately). A plug-in power meter gives the best
  figure.
* For graphics cards, set a **temperature limit** (80–85 °C is a common
  choice) and, if you like, a **power limit**. The session stops if a limit is
  crossed three readings in a row.

## 4. Add a pool and a payout address

Open **Pools & payouts**.

* **Pool:** copy the address your pool lists for your coin, such as
  `stratum+tcp://rvn.pool.example:6060` or `stratum+ssl://…`. Give a worker
  name (for example `rig1`) and the pool's fee. Most pools need no password;
  if yours does, it is stored encrypted for your Windows account only.
* **Payout address:** paste your **public** receiving address for that coin.
  The app checks its format and checksum. **Never enter a seed phrase
  (12 or 24 words) or a private key.** The app refuses them, and mining never
  needs them.

## 5. Mine

### By hand

On the **Dashboard**, choose the coin, pool and payout address, and press
**Start mining**. The checklist shows anything missing. While mining you see
the hashrate, accepted and rejected shares and, for graphics cards, each
card's temperature, power and fan speed.

**Pause** stops the miner and keeps the session; **Resume** checks
everything again and continues. **Stop** ends the session. Closing the window
stops mining too.

### Smart Mining

Smart Mining mines whichever of your chosen coins earns the most after
electricity, pool fees and developer fees, and moves to another coin only
when it is clearly better.

1. Open **Smart Mining**.
2. In **Smart session**, tick the coins to use, with a pool and payout
   address for each.
3. Enter your hashrate for each coin, if the app has not measured one yet
   (published benchmarks for your card are a good start; after five minutes
   of mining a coin, the app uses its own measurement).
4. Press **Start Smart Mining**.

The app fetches live prices and network data, starts the best coin, and
re-checks every 5 minutes. It switches only when the gain is at least your
**minimum improvement** (Settings, default 5%) and at least your **minimum
minutes between switches** (default 30) have passed. If every coin would lose
money, it stops and tells you why. Every switch appears in **History & audit**.

### Profit calculator

The lower part of the Smart Mining page compares coins without mining. Press
**Fill with live data**, check the figures, and press **Calculate**.

## 6. Laptops

In **Settings → Laptop and resources**:

* **Pause on battery** (on by default) pauses mining when you unplug and
  continues when you plug back in.
* **Mine only while I'm away** pauses when you use the keyboard or mouse.
* Monero needs about 2.5 GB of free memory in fast mode; **Light** mode needs
  about 400 MB but is much slower. Graphics-card mining needs about 800 MB of
  free memory.

## 7. ASICs

If you own an ASIC miner, open **ASICs** and add it by its local IP address
(or tick the permission box and scan your network). The app shows its
hashrate, shares, temperatures, fans and pools, and can switch its pool where
the firmware allows it. The ASIC keeps mining on its own; the app only
watches it.

## 8. Updates

**Settings → Updates → Check now** asks GitHub whether a newer version has
been published. If there is one, **Open release page** opens it in your
browser; download the installer, check its hash as in step 1, and run it.
Your settings and history are kept. The app never downloads or installs
updates by itself. You can let it check each time it opens.

## Troubleshooting

| Problem | What to do |
| --- | --- |
| "cannot be mined on this computer" | Check the Hardware page. GPU coins need an NVIDIA or AMD card with 4 GB or more. |
| "has not been trusted yet" / "file changed" | Inspect and trust the miner again in Settings. If you did not update it yourself, delete it and download it again. |
| The miner closes at once | The pool may be wrong or unreachable; the pool is put on a short cooldown. Check the address, then try again. The miner's own window shows the reason. |
| "only N MB of memory is free" | Close other programs, or choose Light mode for Monero. |
| Antivirus removed the miner | Restore it only if it is your verified copy, then trust it again. |
| Smart Mining "did not start" | The message lists each coin and the reason, for example a missing hashrate or no live data. |

The log file's location is shown in **Settings → Integrations**.
