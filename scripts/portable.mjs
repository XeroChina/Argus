// Assemble the Windows portable package layout and archive:
//   Argus/
//     argus.exe          (root launcher built from argus-portable-launcher)
//     portable           (marker file enabling portable Data/ storage)
//     Program/argus.exe  (main self-contained executable)
//     Data/              (empty directory for all user files)
//
//   node scripts/portable.mjs [--arch x64|arm64] [--out-dir <dir>] [--skip-smoke]
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { validateBuildInfo } from "./bundle.mjs";
import { cleanupTestProfile } from "./lib/owned-test.mjs";
import { verifyComctl32Imports } from "./lib/pe-imports.mjs";
import { parseArchFlag, resolveWindowsTarget, verifyPeArchitecture } from "./lib/windows-target.mjs";

const root = resolve(import.meta.dirname, "..");

function parseOutDir(argv) {
  const rest = [];
  let outDir = null;
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--out-dir") {
      outDir = argv[++i] ?? "";
    } else if (arg.startsWith("--out-dir=")) {
      outDir = arg.slice("--out-dir=".length);
    } else {
      rest.push(arg);
    }
  }
  return { outDir, rest };
}

function readBuildInfo(binary, version) {
  const identifier = `dev.argus.taskmanager.test.portable-info-${process.pid}`;
  try {
    const result = spawnSync(
      binary,
      ["--argus-build-info", "--hidden", "--test", "--identifier", identifier],
      { encoding: "utf8", windowsHide: true, timeout: 10000 },
    );
    if (result.error) throw result.error;
    if (result.status !== 0) throw new Error(`Executable build information failed (${result.status})`);
    return validateBuildInfo(JSON.parse(result.stdout), version);
  } finally {
    cleanupTestProfile(identifier);
  }
}

function readCrossVersionInfo(binary, version) {
  const result = spawnSync(
    "powershell.exe",
    [
      "-NoProfile",
      "-Command",
      "$v = (Get-Item -LiteralPath $env:ARGUS_BIN_PATH).VersionInfo; @{ build = $v.ProductVersion; fileVersion = $v.FileVersion } | ConvertTo-Json -Compress",
    ],
    {
      encoding: "utf8",
      windowsHide: true,
      timeout: 10000,
      env: { ...process.env, ARGUS_BIN_PATH: binary },
    },
  );
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`Executable version resource check failed (${result.status})`);
  const parsed = JSON.parse(result.stdout);
  const buildKind = parsed.build?.includes("+") || version.includes("-") ? "test" : "stable";
  return validateBuildInfo(
    { version, build: parsed.build, buildKind, fileVersion: parsed.fileVersion },
    version,
  );
}

function createPortableZip(stageDir, zipPath) {
  const script = [
    "$ErrorActionPreference = 'Stop'",
    "Add-Type -AssemblyName System.IO.Compression",
    "Add-Type -AssemblyName System.IO.Compression.FileSystem",
    "if (Test-Path -LiteralPath $env:ARGUS_PORTABLE_ZIP) { Remove-Item -LiteralPath $env:ARGUS_PORTABLE_ZIP -Force }",
    "$zip = [System.IO.Compression.ZipFile]::Open($env:ARGUS_PORTABLE_ZIP, [System.IO.Compression.ZipArchiveMode]::Create)",
    "try {",
    "  $base = (Resolve-Path -LiteralPath $env:ARGUS_PORTABLE_DIR).Path",
    "  $files = @(",
    "    'argus.exe',",
    "    'portable',",
    "    'Program\\argus.exe'",
    "  )",
    "  foreach ($rel in $files) {",
    "    $full = Join-Path $base $rel",
    "    $entry = 'Argus/' + ($rel -replace '\\\\', '/')",
    "    [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $full, $entry, [System.IO.Compression.CompressionLevel]::Optimal) | Out-Null",
    "  }",
    "  [void]$zip.CreateEntry('Argus/Data/')",
    "} finally {",
    "  $zip.Dispose()",
    "}",
  ].join("\n");
  const result = spawnSync("powershell.exe", ["-NoProfile", "-Command", script], {
    windowsHide: true,
    stdio: "inherit",
    env: {
      ...process.env,
      ARGUS_PORTABLE_DIR: stageDir,
      ARGUS_PORTABLE_ZIP: zipPath,
    },
  });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`ZIP packaging failed (${result.status})`);
}

function verifyLauncherForwardsUpdaterCheck(launcherExe) {
  const result = spawnSync(launcherExe, ["--argus-updater-check"], {
    windowsHide: true,
    timeout: 30000,
  });
  if (result.error) throw result.error;
  if (result.status !== 1) {
    throw new Error(`Expected portable launcher --argus-updater-check exit code 1, got ${result.status}`);
  }
}

export function packagePortable(argv = process.argv.slice(2)) {
  if (process.platform !== "win32") {
    throw new Error("Portable packaging currently supports Windows.");
  }
  const { arch: requestedArch, rest: afterArch } = parseArchFlag(argv);
  const { outDir: requestedOutDir, rest } = parseOutDir(afterArch);
  const skipSmoke = rest.includes("--skip-smoke");
  const target = resolveWindowsTarget(requestedArch);

  const metadata = JSON.parse(readFileSync(join(root, "resources/app.json"), "utf8"));
  const version = JSON.parse(readFileSync(join(root, "package.json"), "utf8")).version;
  if (version !== metadata.version) throw new Error("Application version metadata differs");

  const profileDir = target.cross
    ? join(root, "target", target.rustTarget, "release")
    : join(root, "target/release");
  const mainExe = join(profileDir, "argus.exe");
  const launcherExe = join(profileDir, "argus-portable-launcher.exe");
  for (const file of [mainExe, launcherExe]) {
    if (!existsSync(file)) throw new Error(`Missing release binary: ${file}`);
  }

  const mainImage = readFileSync(mainExe);
  verifyPeArchitecture(mainImage, target.arch);
  verifyComctl32Imports(
    mainImage,
    readFileSync(join(process.env.SystemRoot ?? "C:\\Windows", "System32", "comctl32.dll")),
  );
  verifyPeArchitecture(readFileSync(launcherExe), target.arch);

  const build = target.cross
    ? readCrossVersionInfo(mainExe, version)
    : readBuildInfo(mainExe, version);

  const outDir = resolve(root, requestedOutDir || "target/portable");
  const stageDir = join(outDir, "Argus");
  rmSync(stageDir, { recursive: true, force: true });
  mkdirSync(join(stageDir, "Program"), { recursive: true });
  mkdirSync(join(stageDir, "Data"), { recursive: true });

  copyFileSync(launcherExe, join(stageDir, "argus.exe"));
  copyFileSync(mainExe, join(stageDir, "Program", "argus.exe"));
  writeFileSync(join(stageDir, "portable"), "");

  if (!target.cross && !skipSmoke) {
    verifyLauncherForwardsUpdaterCheck(join(stageDir, "argus.exe"));
  }

  const zipName = `${metadata.productName}_${build.build}_${target.arch}-portable.zip`;
  const zipPath = join(outDir, zipName);
  createPortableZip(stageDir, zipPath);

  const digest = createHash("sha256").update(readFileSync(zipPath)).digest("hex");
  writeFileSync(join(outDir, "SHA256SUMS.txt"), `${digest}  ${zipName}\n`);
  console.log(zipPath);
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  packagePortable();
}
