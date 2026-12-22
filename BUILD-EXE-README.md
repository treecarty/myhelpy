# Build MyHelpy.exe with GitHub (no Rust on your PC needed)

GitHub compiles it on a Windows machine for free and gives you the `.exe`.

## 1. Make a GitHub repo
1. Sign in at github.com, click **+ > New repository**, name it `myhelpy`, keep it **Public**
   (public repos get unlimited free build minutes) or Private (free minutes are limited), click **Create**.
2. On the new repo page click **uploading an existing file**.
3. Unzip `myhelpy.tar.gz` (7-Zip handles `.tar.gz`) and drag the **contents** of the `myhelpy`
   folder into the page. Make sure the hidden `.github` folder goes up too: if your file manager
   hides it, enable "show hidden items". The folder must end up at `.github/workflows/windows.yml`.
   (Drag-and-drop of folders works in Chrome/Edge/Firefox; do NOT upload the `target` folder.)
4. Click **Commit changes**.

Or with git installed:
```
cd myhelpy
git init
git add .
git commit -m "MyHelpy"
git branch -M main
git remote add origin https://github.com/YOURNAME/myhelpy.git
git push -u origin main
```

## 2. Run the build
1. Open the repo's **Actions** tab. If asked, click **I understand my workflows, enable them**.
2. Click **Build Windows exe** on the left, then **Run workflow > Run workflow**.
3. Wait about 3-6 minutes until the run has a green tick.

## 3. Download the exe
Open the finished run, scroll to **Artifacts**, click **myhelpy-windows**. You get a zip containing
`myhelpy.exe`. Unzip it anywhere and double-click it. He appears on the desktop; middle-click him
for Settings. Quit from Settings.

## Optional: a proper Release
Make a tag and GitHub attaches the exe to a Release page:
```
git tag v0.1.0
git push origin v0.1.0
```
(Or in the browser: **Releases > Draft a new release**, type a new tag like `v0.1.0`, publish.)

## If the build fails (red cross)
Click the failed run, then the **Build** step, and read the first line starting with `error`.
Send me that text and I'll fix it. This code has never been compiled on Windows by me (I have no
Windows toolchain here), so a first-time error is possible.

## Windows notes
- Windows SmartScreen may say "unknown publisher" because the exe isn't signed: **More info > Run anyway**.
- Start with Windows: press `Win+R`, type `shell:startup`, and put a shortcut to `myhelpy.exe` there.
- Stop it: Settings > Quit, or Task Manager > end `myhelpy.exe`.
- The Windows build is the plain pet only: float mode, bubbles, water reminders and the message editor.
  The AI chat, desktop control, music reaction and timer are not compiled into the Windows exe at all.
- Antivirus sometimes flags new unsigned exes; that's a false alarm for your own build.
