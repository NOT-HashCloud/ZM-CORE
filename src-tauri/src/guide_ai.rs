// ZM Core v3.3 -- guide_ai.rs
// FIX #206/#211/#216/#217/#218: Omni-Route Free Multi-AI Waterfall + Windows DPAPI Key Vault.
// FIX #226 (Choice 3-A): 3-Layer Game Brain + Persistent Multi-Chat Memory & Personalization:
//   1. Preloaded 28-Game Technical & Mechanics Database (instant alias/exe identification, save/config
//      paths, engine/anti-cheat quirks, verified NVIDIA/laptop stutter & crash fixes, core systems).
//   2. Live Multi-Source RAG Connector: PCGamingWiki MediaWiki JSON/Wikitext API (for crashes, FPS,
//      saves, config, ultrawide, controllers) + Live Web/Wiki Walkthrough Search, backed by a 7-day
//      local disk cache (%APPDATA%\ZMCore\game_db_cache.json).
//   3. Persistent Per-Game Chat Threads & Personalized Player Profile (%APPDATA%\ZMCore\guide_chats.json)
//      with multi-turn conversation history, auto-detected CPU/GPU/RAM/Laptop specs, and playtime link.

use crate::security::{
  appdata_zmcore_dir, assert_main_window, assert_trusted_window, assign_child_to_network_job,
  read_dpapi_file, secure_curl_get, secure_curl_post_json, wipe_and_delete_file,
  write_dpapi_file_atomic,
};
use crate::win_utils::{clean_command, wide_null, SYS32_CURL};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::net::{SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Window};

const NO_WIN: u32 = 0x0800_0000;
const HKEY_LOCAL_MACHINE: isize = 0x8000_0002u32 as i32 as isize;
const KEY_READ_VAL: u32 = 0x20019;

const MAX_GAME_CHARS: usize = 120;
const MAX_QUESTION_CHARS: usize = 1600;
const MAX_AI_REPLY_BYTES: usize = 2 * 1024 * 1024;
const MAX_THREADS: usize = 45;
const MAX_MSGS_PER_THREAD: usize = 60;
const HISTORY_CONTEXT_TURNS: usize = 8;
const RAG_CACHE_TTL_SECS: u64 = 7 * 24 * 3600;
const RAG_CACHE_MAX_ENTRIES: usize = 140;

const GUIDE_RAG_UA: &str = "ZMCoreGameCompanion/3.3 (Windows NT 10.0; Win64; x64; GameGuideRAG)";
const ZMK_MAGIC: &[u8; 8] = b"ZMKEYS01";
const ZMK_KEY: &[u8; 32] = b"ZMCORE-GUIDE-AI-KEYS-2026-V31!!!";

static VAULT_LOCK: Mutex<()> = Mutex::new(());
static CHATS_LOCK: Mutex<()> = Mutex::new(());
static RAG_CACHE_LOCK: Mutex<()> = Mutex::new(());
static LOCAL_RIG_CACHE: OnceLock<String> = OnceLock::new();

#[repr(C)]
struct GuideMemStatusEx {
  dw_length: u32,
  dw_memory_load: u32,
  ull_total_phys: u64,
  ull_avail_phys: u64,
  ull_total_page_file: u64,
  ull_avail_page_file: u64,
  ull_total_virtual: u64,
  ull_avail_virtual: u64,
  ull_avail_extended_virtual: u64,
}

#[link(name = "advapi32")]
extern "system" {
  fn RegOpenKeyExW(h_key: isize, sub_key: *const u16, options: u32, sam: u32, phk: *mut isize) -> i32;
  fn RegQueryValueExW(
    h_key: isize,
    val_name: *const u16,
    res: *const u32,
    lp_type: *mut u32,
    lp_data: *mut u8,
    lpcb_data: *mut u32,
  ) -> i32;
  fn RegCloseKey(h_key: isize) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
  fn GlobalMemoryStatusEx(buf: *mut GuideMemStatusEx) -> i32;
}

// ======================= DATA STRUCTURES =======================

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct GuideAiKeys {
  #[serde(default)]
  pub gemini_key: String,
  #[serde(default)]
  pub groq_key: String,
  #[serde(default)]
  pub openrouter_key: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct DpapiKeyVault {
  #[serde(default)]
  user: GuideAiKeys,
  #[serde(default)]
  bundled: GuideAiKeys,
}

#[derive(Serialize, Clone, Default)]
pub struct GuideAiKeyStatus {
  pub gemini_set: bool,
  pub groq_set: bool,
  pub openrouter_set: bool,
  pub bundled_ready: bool,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct GuideChatMessage {
  pub role: String, // "user" | "bot"
  pub text: String,
  pub meta: String,
  pub ts_sec: u64,
  pub wrong: bool, // FIX #251: the player marked this answer as wrong
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct GuideChatThread {
  pub id: String,
  pub title: String,
  pub game: String,
  pub updated_sec: u64,
  pub messages: Vec<GuideChatMessage>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct GuidePlayerProfile {
  pub player_name: String,
  pub rig_summary: String,
  pub playstyle_note: String,
  pub game_notes: HashMap<String, String>,
  pub game_progress: HashMap<String, String>, // FIX #252: chapter, area or last boss per game
  pub notes_name: String,                     // FIX #292: the imported text file
  pub notes_chars: usize,
}

// FIX #251: one answer that was marked as wrong.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct WrongAnswer {
  ts_sec: u64,
  game: String,
  question: String,
  answer: String,
  meta: String,
}

#[derive(Serialize, Clone)]
pub struct WrongAnswerReply {
  pub thread: GuideChatThread,
  pub count: usize,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct GuideChatsDisk {
  profile: GuidePlayerProfile,
  threads: Vec<GuideChatThread>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct RagCacheEntry {
  ts_sec: u64,
  text: String,
  source_tag: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct RagCacheDisk {
  entries: HashMap<String, RagCacheEntry>,
}

#[derive(Serialize, Clone)]
pub struct PreloadedGameMeta {
  pub title: String,
  pub genre: String,
}

#[derive(Serialize, Clone)]
pub struct GuideWorkspacePayload {
  pub profile: GuidePlayerProfile,
  pub detected_rig: String,
  pub threads: Vec<GuideChatThread>,
  pub preloaded_games: Vec<PreloadedGameMeta>,
  pub key_status: GuideAiKeyStatus,
  pub wrong_count: usize,
}

#[derive(Serialize, Clone)]
pub struct GuideAiReply {
  pub ok: bool,
  pub answer: String,
  pub provider: String,
  pub tried: Vec<String>,
  pub error: String,
  pub thread_id: String,
  pub detected_game: String,
  pub sources_used: Vec<String>,
  pub thread: Option<GuideChatThread>,
}

// ======================= LAYER 1: PRELOADED 28-GAME DATABASE =======================

struct PreloadedGameEntry {
  title: &'static str,
  pcgw_title: &'static str,
  aliases: &'static [&'static str],
  genre: &'static str,
  engine_tech: &'static str,
  saves_and_cfg: &'static str,
  known_fixes: &'static str,
  mechanics_primer: &'static str,
}

const PRELOADED_GAMES_DB: &[PreloadedGameEntry] = &[
  PreloadedGameEntry {
    title: "Elden Ring",
    pcgw_title: "Elden Ring",
    aliases: &["elden ring", "eldenring", "shadow of the erdtree", "sote", "eldenring.exe"],
    genre: "Open-World Souls Action RPG",
    engine_tech: "FromSoftware Dantelion Engine, DirectX 12, 60 FPS native cap, Easy Anti-Cheat (EAC).",
    saves_and_cfg: "Saves & GraphicsConfig.xml: %APPDATA%\\EldenRing\\<Steam64ID>\\ER0000.sl2 (.co2 for Seamless Co-op).",
    known_fixes: "Stutter/frame drops: set Shader Cache Size to 10 GB+ in NVIDIA Control Panel, turn Ray Tracing OFF in game, disable Microsoft Device Association Root Enumerator in Device Manager if periodic 1-sec freezes occur, and play Borderless Windowed if G-Sync flickers. Controller not working: disable extra virtual gamepads or enable Steam Input.",
    mechanics_primer: "Standard weapons upgrade to +25 via Smithing Stones [1]-[8] + Ancient Dragon; unique/boss weapons upgrade to +10 via Somber Smithing Stones [1]-[9] + Somber Ancient. Soft caps: Vigor 40/60, Endurance 50, Mind 38, Str/Dex/Int/Fai/Arc 50/80. Scadutree Fragments scale DLC damage/negation only.",
  },
  PreloadedGameEntry {
    title: "Sekiro: Shadows Die Twice",
    pcgw_title: "Sekiro: Shadows Die Twice",
    aliases: &["sekiro", "shadows die twice", "sekiro.exe"],
    genre: "Shinobi Action / Posture Combat",
    engine_tech: "FromSoftware Engine, DirectX 11, 60 FPS lock (unlockable via Sekiro FPS Unlocker mod).",
    saves_and_cfg: "Saves: %APPDATA%\\Sekiro\\<Steam64ID>\\S0000.sl2 | GraphicsConfig.xml in %APPDATA%\\Sekiro\\",
    known_fixes: "Wrong GPU on laptops: force High-Performance NVIDIA processor on sekiro.exe in Windows Graphics Settings (otherwise runs at ~15-25 FPS on iGPU). Controller ignored: unplug secondary HID keyboards/vJoy or use HidHide so Sekiro binds XInput Slot 0.",
    mechanics_primer: "Deflecting builds posture damage and never breaks your own posture even at full bar; Mikiri Counter beats thrust Perilous attacks, Jump Kick beats sweeps, Dodge/Umbrella beats grabs. Attack Power scales via Boss Memories; Vitality/Posture via 4 Prayer Beads per necklace.",
  },
  PreloadedGameEntry {
    title: "Dark Souls III",
    pcgw_title: "Dark Souls III",
    aliases: &["dark souls 3", "dark souls iii", "ds3", "darksoulsiii.exe"],
    genre: "Action RPG / Soulslike",
    engine_tech: "FromSoftware Engine, DirectX 11, 60 FPS cap.",
    saves_and_cfg: "Saves (NOT Steam Cloud by default!): %APPDATA%\\DarkSoulsIII\\<SteamID>\\DS30000.sl2 — back up manually!",
    known_fixes: "Stutter on USB device plug/unplug: disable unused HID devices or use Seamless/QoL mods offline. White screen crash at launch: disable overlays (RivaTuner/Discord overlay) or reset GraphicsConfig.xml in %APPDATA%\\DarkSoulsIII.",
    mechanics_primer: "Standard weapons upgrade +10 (Titanite), Twinkling Titanite & Titanite Scale weapons upgrade +5. Equip load <70.0% prevents fat-roll; Vigor soft caps at 27 (1000 HP) and 40.",
  },
  PreloadedGameEntry {
    title: "Lies of P",
    pcgw_title: "Lies of P",
    aliases: &["lies of p", "lop", "lop-win64-shipping.exe"],
    genre: "Soulslike Action RPG",
    engine_tech: "Unreal Engine 4, DirectX 12 (supports -dx11 launch flag), DLSS / FSR.",
    saves_and_cfg: "Steam Saves: <Steam>\\userdata\\<ID>\\1627720\\ or <GameFolder>\\LiesofP\\Saved\\SaveGames\\; GamePass: %LOCALAPPDATA%\\Packages\\Neowiz...\\SystemAppData\\wgs\\",
    known_fixes: "DX12 crash/stutter: add -dx11 launch argument and enable NVIDIA DLSS Quality. Controller prompts wrong: disable Steam Input so native DualSense/Xbox prompts activate.",
    mechanics_primer: "Blade controls damage/speed/fable art; Handle controls scaling (Motivity/Technique/Advance) & moveset. Staggered enemies (white HP bar outline) require a charged Heavy Attack (R2/RT) to open a Fatal Attack.",
  },
  PreloadedGameEntry {
    title: "Black Myth: Wukong",
    pcgw_title: "Black Myth: Wukong",
    aliases: &["black myth wukong", "black myth: wukong", "wukong", "bmw", "b1-win64-shipping.exe"],
    genre: "Action RPG",
    engine_tech: "Unreal Engine 5, DirectX 12, Full Ray Tracing optional, DLSS / Frame Generation.",
    saves_and_cfg: "Saves: <GameFolder>\\b1\\Saved\\SaveGames\\<SteamID>\\ (auto-backups inside SaveGamesBackup by hour/day!). Config: %LOCALAPPDATA%\\b1\\Saved\\Config\\Windows\\",
    known_fixes: "Heavy FPS loss or traversal stutter on RTX laptops: keep Full Ray Tracing OFF, set Global Illumination & Shadows to Medium/High (Cinematic costs ~35% FPS), use DLSS 65-75% resolution scale, and launch Compatibility Mode if shader compilation crashes.",
    mechanics_primer: "Sparks can be respecced 100% free anytime at any Keeper's Shrine (Reignite the Sparks). Three Smash/Pillar/Thrust stances spend Focus Points charged by Light Attack finishers and Perfect Dodges.",
  },
  PreloadedGameEntry {
    title: "The First Berserker: Khazan",
    pcgw_title: "The First Berserker: Khazan",
    aliases: &["khazan", "first berserker khazan", "khazan-win64-shipping.exe"],
    genre: "Hardcore Action RPG",
    engine_tech: "Unreal Engine 4, DirectX 12 / 11, DLSS / FSR.",
    saves_and_cfg: "Saves & Config: %LOCALAPPDATA%\\BBQ\\Saved\\SaveGames\\ and Config\\WindowsNoEditor\\",
    known_fixes: "Micro-stutter on camera turn: cap FPS via NVIDIA Control Panel slightly below refresh rate, use Borderless Windowed, and set Effects/Shadow quality to High instead of Ultra.",
    mechanics_primer: "Brink Guard (perfect parry) drains enemy Stamina gauge without costing yours; exhausting purple/white stamina bars opens Brutal Attack.",
  },
  PreloadedGameEntry {
    title: "Armored Core VI: Fires of Rubicon",
    pcgw_title: "Armored Core VI: Fires of Rubicon",
    aliases: &["armored core 6", "armored core vi", "ac6", "armoredcore6.exe"],
    genre: "Mech Combat Action",
    engine_tech: "FromSoftware Engine, DirectX 12, up to 120 FPS native, Easy Anti-Cheat.",
    saves_and_cfg: "Saves: %APPDATA%\\ArmoredCore6\\<SteamID>\\AC60000.sl2",
    known_fixes: "Freeze/crash in garage ray tracing: turn Garage Ray Tracing OFF; if EAC fails on startup, verify files or launch offline executable for single-player.",
    mechanics_primer: "ACS Strain (Impact bar): filling yellow stagger bar puts targets into Direct Hit state where high-Direct-Hit-Adjustment weapons deal massive bonus damage. Parts sell back for 100% full price in the shop.",
  },
  PreloadedGameEntry {
    title: "League of Legends",
    pcgw_title: "League of Legends",
    aliases: &["league of legends", "lol", "league", "league of legends.exe"],
    genre: "5v5 MOBA",
    engine_tech: "Riot Engine, DirectX 11, Riot Vanguard anti-cheat (vgc service), Live Client Data API on 127.0.0.1:2999.",
    saves_and_cfg: "Config: C:\\Riot Games\\League of Legends\\Config\\game.cfg & PersistedSettings.json | Logs: Logs\\GameLogs\\",
    known_fixes: "FPS drops/mouse stutter on high-polling mice: drop mouse polling from 4000/8000 Hz to 1000 Hz, disable Discord/GeForce Experience HAGS overlay conflicts, enable 'Prefer DX11' & Borderless, and ensure vgc service is set to Automatic if VAN errors appear.",
    mechanics_primer: "Wave states (freeze, slow push, fast crash), objective timers (Voidgrubs, Drake, Herald, Baron, Atakhan), item power spikes, and vision control around 60-90s before neutral spawns.",
  },
  PreloadedGameEntry {
    title: "Teamfight Tactics",
    pcgw_title: "Teamfight Tactics",
    aliases: &["teamfight tactics", "tft"],
    genre: "8-Player Strategy Auto-Battler",
    engine_tech: "Runs inside League of Legends client/engine (DX11, Riot Vanguard).",
    saves_and_cfg: "Config shared with C:\\Riot Games\\League of Legends\\Config\\game.cfg",
    known_fixes: "Black screen loading into carousel: force Borderless in game.cfg (WindowMode=2), clear Riot Client cache in %LOCALAPPDATA%\\Riot Games\\, and disable third-party hook overlays.",
    mechanics_primer: "Economy interest: +1 gold per 10g up to 50g max (+5g/round). Standard leveling: Lvl 4 at 2-1, Lvl 5 at 2-5, Lvl 6 at 3-2, Lvl 7 at 4-1, Lvl 8 at 4-2 (Fast 8 rolldown for 4-cost 2-stars), Lvl 9 for 5-cost cap. Pool sizes for 4-costs (10 copies) & 5-costs (9 copies) mean scouting contested units is critical before rolling for 3-stars.",
  },
  PreloadedGameEntry {
    title: "2XKO",
    pcgw_title: "2XKO",
    aliases: &["2xko", "project l", "lion-win64-shipping.exe", "2xko-win64-shipping.exe"],
    genre: "2v2 Tag-Team Fighting Game",
    engine_tech: "Unreal Engine, DirectX 12/11, 60 FPS locked gameplay simulation, Riot Vanguard anti-cheat, Rollback Netcode.",
    saves_and_cfg: "Settings & Logs: %LOCALAPPDATA%\\Lion\\Saved\\Config\\WindowsClient\\ (or %LOCALAPPDATA%\\2XKO\\Saved\\).",
    known_fixes: "ZM Core Auto-Clip & Smooth Alt-Tab: set Display Mode in 2XKO Video Settings to Borderless Windowed (Exclusive Fullscreen blocks GDI combo OCR). Controller double-input or PS5 DualSense issues: close Steam in the background (or disable Steam Desktop Configuration) so 2XKO's native RawInput/XInput driver reads your stick/pad once. Micro-rollback stutter: use Ethernet or disable Wi-Fi background scanning, and ensure gameplay hits solid 60 FPS.",
    mechanics_primer: "2v2 Tag Fighter with L / M / H / S1 / S2 / Tag (T) buttons (no motion quarter-circles required). Pick a Fuse pre-match (e.g., Double Down for DHC supers, 2X Assist for double assist calls, Freestyle for double handshake tags, Juggernaut or Sidekick to focus on one champion). Defensive tools: retreating guard, Pushblock, Parry, and Dynamic Save (combo breaker).",
  },
  PreloadedGameEntry {
    title: "Legends of Runeterra",
    pcgw_title: "Legends of Runeterra",
    aliases: &["legends of runeterra", "lor", "bacon", "lor.exe"],
    genre: "Strategy Card Game / Path of Champions Roguelike",
    engine_tech: "Unity Engine (Riot --launch-product=bacon).",
    saves_and_cfg: "Local cache & logs: %LOCALAPPDATA%\\Riot Games\\Legends of Runeterra\\",
    known_fixes: "Stuck at login / error 170000: sign out of Riot Client, delete %LOCALAPPDATA%\\Riot Games\\Riot Client\\Data, and check system clock sync. Uncap 30/60 FPS menu sluggishness by setting Frame Rate to 60+ in Video options.",
    mechanics_primer: "Spell speeds: Burst/Focus resolve instantly without passing priority; Fast spells go on stack; Slow spells require open action outside combat. Up to 3 spell mana banks at round end. Path of Champions uses Champion Stars, Relics, and Powers.",
  },
  PreloadedGameEntry {
    title: "EA Sports FC 25",
    pcgw_title: "EA Sports FC 25",
    aliases: &["ea sports fc 25", "ea sports fc 26", "ea fc", "fc 25", "fc 26", "fc25", "fc26", "fifa", "fifa 23", "fc25.exe"],
    genre: "Football Simulation",
    engine_tech: "Frostbite Engine, DirectX 12, EA Javelin Anticheat.",
    saves_and_cfg: "Settings & Squad files: %LOCALAPPDATA%\\EA SPORTS FC 25\\ (fcsetup.ini) or Documents\\FC 25\\",
    known_fixes: "Severe cutscene/corner FPS drop & input delay on PC: set Frame Rate to 'No Limit on FPS' in game, lock max FPS to your monitor Hz in NVIDIA Control Panel, turn Hair Strands OFF, set Cloth/Crowd Quality to Medium, and play Borderless/Fullscreen with VSync Off in-game (On in NVCP if tearing). EA Anticheat splash crash: repair EAAntiCheat.Installer.exe as Admin in game folder and close DS4Windows if Javelin blocks virtual drivers.",
    mechanics_primer: "FC IQ Player Roles (+ / ++ familiarity), PlayStyles & PlayStyles+, Timed Finishing, Precision Passing, R1/RB Technical Dribbling, L1+R1 low driven / cancel mechanics.",
  },
  PreloadedGameEntry {
    title: "Counter-Strike 2",
    pcgw_title: "Counter-Strike 2",
    aliases: &["counter-strike 2", "counter strike 2", "cs2", "cs2.exe"],
    genre: "5v5 Tactical FPS",
    engine_tech: "Source 2 Engine, DirectX 11 / Vulkan (-vulkan), VAC, Game State Integration (GSI) on 127.0.0.1:29982.",
    saves_and_cfg: "Configs & autoexec.cfg: <Steam>\\steamapps\\common\\Counter-Strike Global Offensive\\game\\csgo\\cfg\\",
    known_fixes: "Frame-time spikes / rubberbanding: set NVIDIA Reflex to Enabled (not +Boost if CPU-bound on laptop), set High Dynamic Range to Performance, MSAA 2x/4x, disable Steam Overlay browser tabs, and check Packet Loss/Jitter graph in Telemetry HUD.",
    mechanics_primer: "Counter-strafing (tap opposite movement key to hit 0 velocity before shooting), volumetric smokes cleared temporarily by HE grenades, MR12 economy ($1400-$3400 loss bonus).",
  },
  PreloadedGameEntry {
    title: "Wuthering Waves",
    pcgw_title: "Wuthering Waves",
    aliases: &["wuthering waves", "wuwa", "client-win64-shipping.exe"],
    genre: "Open-World Action RPG (Gacha)",
    engine_tech: "Unreal Engine 4, DirectX 12 / DirectX 11 (-dx11), DLSS / Frame Gen / 120 FPS option.",
    saves_and_cfg: "Config & Engine.ini / LocalStorage.db: <GameFolder>\\Wuthering Waves Game\\Client\\Saved\\Config\\WindowsNoEditor\\ and LocalStorage\\",
    known_fixes: "UE4 Fatal Error or DX12 stutter: tick 'Launch with DirectX 11' on the launcher, update NVIDIA driver, and keep Shadow Quality on Medium/High. Pity: 80 hard pity on Featured Resonator (50/50) and 80 GUARANTEED (100%) on Featured Weapon banner!",
    mechanics_primer: "Combat loop: build Concerto Energy to trigger Outro Skill buffs into next Resonator's Intro Skill; fill Forte Circuit gauge for heavy skills; equip 5 Echoes (4-3-3-1-1 or 4-4-1-1-1 cost up to 12 cost) matching Sonata Set effects.",
  },
  PreloadedGameEntry {
    title: "Genshin Impact",
    pcgw_title: "Genshin Impact",
    aliases: &["genshin impact", "genshin", "genshinimpact.exe"],
    genre: "Open-World Elemental Action RPG (Gacha)",
    engine_tech: "Unity Engine, DirectX 11, 60 FPS cap on PC.",
    saves_and_cfg: "Registry settings: HKCU\\Software\\miHoYo\\Genshin Impact | Screenshots: <GameFolder>\\Genshin Impact Game\\ScreenShot\\",
    known_fixes: "Controller input ignored: switch Control Type from Keyboard to Controller inside Settings -> Controls every time if launched before pad connected.",
    mechanics_primer: "Elemental Reactions (Vaporize/Melt amplifying; Hyperbloom/Burgeon/Swirl transformative; Quicken/Aggravate/Spread additive; Nightsoul/Lunar mechanics). Character pity: soft pity starts pull 74, hard cap 90 (50/50 + Capturing Radiance).",
  },
  PreloadedGameEntry {
    title: "Honkai: Star Rail",
    pcgw_title: "Honkai: Star Rail",
    aliases: &["honkai star rail", "honkai: star rail", "hsr", "starrail.exe"],
    genre: "Turn-Based Sci-Fi RPG (Gacha)",
    engine_tech: "Unity Engine, DirectX 11.",
    saves_and_cfg: "Registry settings: HKCU\\Software\\Cognosphere\\Star Rail",
    known_fixes: "Unity crash at train loading screen: set Lighting Quality from Very High down to High/Medium and run launcher Repair.",
    mechanics_primer: "Speed breakpoints (134 SPD = 2 actions in Cycle 0; 160 SPD = 4 actions in first 2 cycles), Toughness Break / Super Break, Follow-up, DoT, and Summon/Remembrance team archetypes. Character pity: soft 74, hard 90; Light Cone soft 65, hard 80 (75/25).",
  },
  PreloadedGameEntry {
    title: "Zenless Zone Zero",
    pcgw_title: "Zenless Zone Zero",
    aliases: &["zenless zone zero", "zzz", "zenlesszonezero.exe"],
    genre: "Urban Action Combat RPG (Gacha)",
    engine_tech: "Unity Engine, DirectX 11, Unlimited FPS option.",
    saves_and_cfg: "Settings in HKCU\\Software\\miHoYo\\ZenlessZoneZero",
    known_fixes: "Lumina Square CPU stutter: set Crowd Density and Mirror Reflections to Medium, enable Unlimited FPS with G-Sync.",
    mechanics_primer: "Daze bar -> Stunned multiplier window + Chain Attacks; Defensive Assist (gold flash parry) vs Evasive Assist (red flash); Anomaly Disorder bursts when stacking two distinct Elemental Anomalies.",
  },
  PreloadedGameEntry {
    title: "Cyberpunk 2077",
    pcgw_title: "Cyberpunk 2077",
    aliases: &["cyberpunk 2077", "cyberpunk", "phantom liberty", "cyberpunk2077.exe"],
    genre: "Open-World Sci-Fi Action RPG",
    engine_tech: "REDengine 4, DirectX 12, DLSS 3.5+ Ray Reconstruction & Frame Generation.",
    saves_and_cfg: "Saves: %USERPROFILE%\\Saved Games\\CD Projekt Red\\Cyberpunk 2077\\ | UserSettings.json: %LOCALAPPDATA%\\CD Projekt Red\\Cyberpunk 2077\\",
    known_fixes: "Crash after update with mods: delete r6\\cache\\modded, bin\\x64\\version.dll, and update Cyber Engine Tweaks/RED4ext. Best laptop FPS: Crowd Density Medium, Volumetric Fog Medium, DLSS Balanced + Frame Gen ON, Path Tracing OFF on 6-8 GB VRAM GPUs.",
    mechanics_primer: "Attributes (Body, Reflexes, Technical Ability, Intelligence, Cool — 1 free full Attribute reset per save; Perk points refund free anytime!). Cyberware Capacity scales via Technical Ability & Edgerunner perk.",
  },
  PreloadedGameEntry {
    title: "The Legend of Zelda: Ocarina of Time",
    pcgw_title: "The Legend of Zelda: Ocarina of Time",
    aliases: &["ocarina of time", "zelda ocarina of time", "oot", "soh.exe", "ship of harkinian"],
    genre: "Action-Adventure",
    engine_tech: "Native PC Port (Ship of Harkinian DX11/OpenGL) or Switch/N64 Emulated Repack (Yuzu/Ryujinx/Citron).",
    saves_and_cfg: "Emulator saves: Right-click game in emulator -> Open Save Data Directory (or %APPDATA%\\yuzu\\nand\\user\\save\\ / %APPDATA%\\Ryujinx\\bis\\user\\save\\); Ship of Harkinian saves beside soh.exe.",
    known_fixes: "Switch emulator repack stutter/black screen: select Vulkan backend with NVIDIA GPU selected in Graphics -> API, enable Asynchronous Shader Building + Disk Pipeline Cache, and keep Resolution Scale at 2x (1440p/4K) with Docked Mode enabled.",
    mechanics_primer: "Child Dungeons (Deku Tree -> Dodongo's Cavern -> Jabu-Jabu) -> Master Sword -> Adult Temples (Forest -> Fire -> Water -> Shadow / Spirit). Play Song of Time, Epona's Song, Saria's Song, Sun's Song, Song of Storms.",
  },
  PreloadedGameEntry {
    title: "Baldur's Gate 3",
    pcgw_title: "Baldur's Gate 3",
    aliases: &["baldurs gate 3", "baldur's gate 3", "bg3", "bg3_dx11.exe", "bg3.exe"],
    genre: "Party CRPG (D&D 5e)",
    engine_tech: "Divinity 4.0 Engine, DirectX 11 & Vulkan.",
    saves_and_cfg: "Saves & Mods: %LOCALAPPDATA%\\Larian Studios\\Baldur's Gate 3\\PlayerProfiles\\Public\\Savegames\\Story\\",
    known_fixes: "Act 3 Lower City CPU FPS drop: use DirectX 11 (bg3_dx11.exe) on NVIDIA GPUs, disable Dynamic Crowds, and enable DLSS Quality.",
    mechanics_primer: "Action + Bonus Action + Movement per turn; Short Rest (2 per Long Rest) vs Long Rest (advances camp companion scenes); Withers unlocks cheap 100g class/ability respec early in Act 1.",
  },
  PreloadedGameEntry {
    title: "Red Dead Redemption 2",
    pcgw_title: "Red Dead Redemption 2",
    aliases: &["red dead redemption 2", "rdr2", "rdr2.exe"],
    genre: "Open-World Western Action-Adventure",
    engine_tech: "RAGE Engine, Vulkan & DirectX 12.",
    saves_and_cfg: "Saves: Documents\\Rockstar Games\\Red Dead Redemption 2\\Profiles\\ | system.xml: Documents\\Rockstar Games\\Red Dead Redemption 2\\Settings\\",
    known_fixes: "ERR_GFX_STATE crash or Unknown Error FFFFFFFF: switch API to Vulkan in system.xml, delete sga_* pipeline cache files in Settings folder, and keep Water Physics at 50% or lower (huge FPS saver).",
    mechanics_primer: "Cores (inner icon = regen speed, refilled by food/rest) vs Bars (outer ring = pool, refilled by tonics). Dead Eye manual tagging unlocks later in Chapter 2.",
  },
  PreloadedGameEntry {
    title: "The Witcher 3: Wild Hunt",
    pcgw_title: "The Witcher 3: Wild Hunt",
    aliases: &["witcher 3", "the witcher 3", "witcher3.exe"],
    genre: "Open-World Fantasy Action RPG",
    engine_tech: "REDengine 3 (Next-Gen v4.04+), DirectX 12 & DirectX 11 executables.",
    saves_and_cfg: "Saves: Documents\\The Witcher 3\\gamesaves\\",
    known_fixes: "DX12 heavy CPU bottleneck / stutter on 6-8 GB VRAM laptops: launch the DirectX 11 mode from REDlauncher (runs 30-45% faster when Ray Tracing is off) and turn NVIDIA HairWorks OFF.",
    mechanics_primer: "Steel sword for humans/beasts, Silver sword for monsters; Oils, Potions & Bombs auto-refill on Meditation using 1 strong alcohol; Quen shield + Dodge (Alt) preserves stamina unlike Roll (Space).",
  },
  PreloadedGameEntry {
    title: "Ghost of Tsushima",
    pcgw_title: "Ghost of Tsushima DIRECTOR'S CUT",
    aliases: &["ghost of tsushima", "ghostoftsushima.exe"],
    genre: "Open-World Samurai Action-Adventure",
    engine_tech: "Sucker Punch / Nixxes PC Engine, DirectX 12, DLSS / FSR Frame Gen.",
    saves_and_cfg: "Saves: Documents\\Ghost of Tsushima DIRECTOR'S CUT\\<SteamID>\\",
    known_fixes: "VRAM leak / slowdown after 1-2 hours on 6-8 GB GPUs: set Texture Quality to High (not Very High), disable Simultaneous DLSS + FSR3 Frame Gen crash if driver conflicts, and disable PlayStation PC SDK overlay if standoff prompt freezes (or cap FPS during Standoff bug).",
    mechanics_primer: "4 Stances counter specific enemies: Stone -> Swordsmen, Water -> Shieldmen, Wind -> Spearmen, Moon -> Brutes. Guiding Wind leads to tracked objectives without HUD clutter.",
  },
  PreloadedGameEntry {
    title: "God of War Ragnarök",
    pcgw_title: "God of War Ragnarök",
    aliases: &["god of war ragnarok", "god of war ragnarök", "gow ragnarok", "gowr.exe"],
    genre: "Action-Adventure",
    engine_tech: "Santa Monica / Jetpack PC Engine, DirectX 12, DLSS / Frame Gen.",
    saves_and_cfg: "Saves: %USERPROFILE%\\Saved Games\\God of War Ragnarök\\<ID>\\",
    known_fixes: "Realm-between-Realms FPS drop or audio crackle: set Tessellation & Reflections to Medium/High, update DLSS DLL, and ensure Windows Spatial Sound is Off if dialogue mutes.",
    mechanics_primer: "Blue rings = Shield Strike interrupt (double tap L1); Yellow rings = Parry; Red rings = Dodge. Frost Awaken / Whiplash empowers elemental status; stun-grab finishes build resources. Main chapters in order: 1 Surviving Fimbulwinter, 2 The Quest for Tyr, 3 Old Friends, 4 Groa's Secret, 5 The Lost Sanctuary, 6 The Reckoning, 7 The Runaway, 8 Into the Fire, 9 The Word of Fate, 10 Forging Destiny, 11 Unleashing Hel, 12 Reunion, 13 Creatures of Prophecy, 14 Unlocking the Mask, 15 Hunting for Solace, 16 The Summoning, 17 The Realms at War, 18 Beyond Ragnarok (after the story).",
  },
  PreloadedGameEntry {
    title: "Hollow Knight",
    pcgw_title: "Hollow Knight",
    aliases: &["hollow knight", "hollow_knight.exe"],
    genre: "2D Metroidvania",
    engine_tech: "Unity Engine, DirectX 11.",
    saves_and_cfg: "Saves: %USERPROFILE%\\AppData\\LocalLow\\Team Cherry\\Hollow Knight\\user1.dat",
    known_fixes: "Input latency on PC: turn V-Sync OFF in game video settings, enable Native Controller Input inside Game Settings -> Controller, and cap frame rate to monitor Hz.",
    mechanics_primer: "Downward nail slash ('pogo') bounces off enemies, spikes, and purple mushrooms; Soul heals via Focus or casts Spells; Bench swaps Charms (Overcharming doubles damage taken).",
  },
  PreloadedGameEntry {
    title: "Clair Obscur: Expedition 33",
    pcgw_title: "Clair Obscur: Expedition 33",
    aliases: &["expedition 33", "clair obscur", "sandfall-win64-shipping.exe"],
    genre: "Turn-Based Reactive RPG",
    engine_tech: "Unreal Engine 5, DirectX 12, DLSS / XeSS / TSR.",
    saves_and_cfg: "Saves & Config: %LOCALAPPDATA%\\Sandfall\\Saved\\SaveGames\\ (Steam / GamePass wgs).",
    known_fixes: "UE5 Lumen shimmer/low FPS: use DLSS Quality, set Global Illumination & Reflections to High instead of Epic, and disable Motion Blur / Film Grain for cleaner parry timing.",
    mechanics_primer: "Real-time Dodge (wider window) vs Parry (tighter window, grants AP + devastating Counterattack when all hits in a combo are parried) + Jump counters and Free Aim weak-point shots; Pictos teach passive Luminas after 4 battles.",
  },
  PreloadedGameEntry {
    title: "Monster Hunter Wilds",
    pcgw_title: "Monster Hunter Wilds",
    aliases: &["monster hunter wilds", "mh wilds", "mhwilds", "monsterhunterwilds.exe"],
    genre: "Co-op Action Hunting RPG",
    engine_tech: "RE Engine, DirectX 12, DirectStorage, DLSS / FSR Frame Generation.",
    saves_and_cfg: "Steam Saves: <Steam>\\userdata\\<ID>\\2246340\\remote\\win64_save\\ | config.ini beside executable.",
    known_fixes: "Texture pop-in or VRAM overflow on 8 GB GPUs: uninstall the optional 70 GB High-Res Texture Pack DLC, set Texture Quality to High (Medium if 6 GB VRAM), install on NVMe SSD for DirectStorage, and delete shader.cache2 after driver updates.",
    mechanics_primer: "Focus Mode highlights red Monster Wounds — hitting wounds with Focus Strikes deals burst damage, topples monsters, and extracts weapon resources (Spirit Gauge, Kinsect extracts, Phials). Seikret mount lets you swap between 2 equipped weapons mid-hunt.",
  },
  PreloadedGameEntry {
    title: "Hades II",
    pcgw_title: "Hades II",
    aliases: &["hades 2", "hades ii", "hades2.exe"],
    genre: "Action Roguelike",
    engine_tech: "Supergiant Custom Engine, DirectX 12 / Vulkan.",
    saves_and_cfg: "Saves: %USERPROFILE%\\Saved Games\\Hades II\\",
    known_fixes: "Micro-stutter: toggle VSync off in game with G-Sync active, and disable Discord Rich Presence if hitching every 15s.",
    mechanics_primer: "Tap vs Hold (Omega) Attack/Special/Cast spending Magick; Arcana Cards equip Grasp passives; Duo & Infusion Boons combine specific Olympian god element counts.",
  },
];

// ======================= HARDWARE RIG AUTO-DETECTION (<0.5 ms) =======================

fn reg_hklm_str(subkey: &str, value: &str) -> String {
  unsafe {
    let sk = wide_null(subkey);
    let vn = wide_null(value);
    let mut hk: isize = 0;
    if RegOpenKeyExW(HKEY_LOCAL_MACHINE, sk.as_ptr(), 0, KEY_READ_VAL, &mut hk) != 0 || hk == 0 {
      return String::new();
    }
    let mut dtype: u32 = 0;
    let mut buf = [0u16; 256];
    let mut cb: u32 = (buf.len() * 2) as u32;
    let st = RegQueryValueExW(
      hk,
      vn.as_ptr(),
      std::ptr::null(),
      &mut dtype,
      buf.as_mut_ptr() as *mut u8,
      &mut cb,
    );
    RegCloseKey(hk);
    if st != 0 || cb < 2 {
      return String::new();
    }
    let u16_len = (cb as usize / 2).min(buf.len());
    let end = buf[..u16_len].iter().position(|&c| c == 0).unwrap_or(u16_len);
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
  }
}

fn detect_local_rig_summary() -> &'static str {
  LOCAL_RIG_CACHE
    .get_or_init(|| {
      let mfg = reg_hklm_str(r"HARDWARE\DESCRIPTION\System\BIOS", "SystemManufacturer");
      let prod = reg_hklm_str(r"HARDWARE\DESCRIPTION\System\BIOS", "SystemProductName");
      let fam = reg_hklm_str(r"HARDWARE\DESCRIPTION\System\BIOS", "SystemFamily");
      let cpu = reg_hklm_str(
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "ProcessorNameString",
      );

      let mut gpus: Vec<String> = Vec::new();
      for idx in ["0000", "0001", "0002", "0003"] {
        let key = format!(
          r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{}",
          idx
        );
        let desc = reg_hklm_str(&key, "DriverDesc");
        if !desc.is_empty() && !gpus.contains(&desc) {
          gpus.push(desc);
        }
      }
      let best_gpu = gpus
        .iter()
        .find(|g| {
          let l = g.to_ascii_lowercase();
          l.contains("nvidia") || l.contains("geforce") || l.contains("rtx") || l.contains("gtx") || l.contains("radeon rx")
        })
        .or_else(|| gpus.first())
        .cloned()
        .unwrap_or_default();

      let ram_gb = unsafe {
        let mut ms: GuideMemStatusEx = std::mem::zeroed();
        ms.dw_length = std::mem::size_of::<GuideMemStatusEx>() as u32;
        if GlobalMemoryStatusEx(&mut ms) != 0 && ms.ull_total_phys > 0 {
          ((ms.ull_total_phys as f64) / 1_073_741_824.0).round() as u32
        } else {
          0
        }
      };

      let model = if !fam.is_empty() && fam != "To be filled by O.E.M." {
        format!("{} ({})", fam, prod)
      } else if !prod.is_empty() {
        format!("{} {}", mfg, prod).trim().to_string()
      } else {
        "Windows 11 PC".to_string()
      };

      let mut parts = Vec::new();
      if !model.is_empty() {
        parts.push(model);
      }
      if !cpu.is_empty() {
        parts.push(cpu);
      }
      if !best_gpu.is_empty() {
        parts.push(best_gpu);
      }
      if ram_gb > 0 {
        parts.push(format!("{} GB RAM, Windows 11 x64", ram_gb));
      }
      parts.join(" | ")
    })
    .as_str()
}

// ======================= DPAPI KEY VAULT =======================

fn sanitize_api_key(raw: &str) -> String {
  raw
    .trim()
    .chars()
    .filter(|c| c.is_ascii_graphic() && !matches!(*c, '\r' | '\n' | ' '))
    .take(256)
    .collect()
}

fn sanitize_keys_struct(k: &GuideAiKeys) -> GuideAiKeys {
  GuideAiKeys {
    gemini_key: sanitize_api_key(&k.gemini_key),
    groq_key: sanitize_api_key(&k.groq_key),
    openrouter_key: sanitize_api_key(&k.openrouter_key),
  }
}

fn has_any(k: &GuideAiKeys) -> bool {
  !k.gemini_key.is_empty() || !k.groq_key.is_empty() || !k.openrouter_key.is_empty()
}

fn zeroize_bytes(buf: &mut [u8]) {
  for b in buf.iter_mut() {
    unsafe {
      std::ptr::write_volatile(b, 0);
    }
  }
}

fn dpapi_vault_path() -> PathBuf {
  appdata_zmcore_dir().join("guide_keys.dpapi")
}

fn is_dev_workspace_dir(dir: &Path) -> bool {
  dir.join("src-tauri").is_dir() || dir.join(".git").exists() || dir.join("setup_zm_core_update.iss").is_file()
}

fn read_vault_unlocked() -> DpapiKeyVault {
  let path = dpapi_vault_path();
  let Some(mut plain) = read_dpapi_file(&path) else {
    return DpapiKeyVault::default();
  };
  let parsed = serde_json::from_slice::<DpapiKeyVault>(&plain).unwrap_or_default();
  zeroize_bytes(&mut plain);
  DpapiKeyVault {
    user: sanitize_keys_struct(&parsed.user),
    bundled: sanitize_keys_struct(&parsed.bundled),
  }
}

fn write_vault_unlocked(vault: &DpapiKeyVault) -> Result<(), String> {
  let path = dpapi_vault_path();
  let mut plain = serde_json::to_vec(vault).map_err(|e| format!("Vault encode error: {}", e))?;
  let res = write_dpapi_file_atomic(&path, &plain);
  zeroize_bytes(&mut plain);
  res
}

fn sync_zmk_into_dpapi_unlocked(vault: &mut DpapiKeyVault) {
  let mut candidates: Vec<PathBuf> = Vec::new();
  if let Ok(exe) = std::env::current_exe() {
    if let Some(dir) = exe.parent() {
      candidates.push(dir.join("guide_keys.zmk"));
    }
  }
  if let Ok(cwd) = std::env::current_dir() {
    let p = cwd.join("guide_keys.zmk");
    if !candidates.contains(&p) {
      candidates.push(p);
    }
  }
  let appdata_zmk = appdata_zmcore_dir().join("guide_keys.zmk");
  if !candidates.contains(&appdata_zmk) {
    candidates.push(appdata_zmk);
  }

  for p in candidates {
    let Ok(bytes) = std::fs::read(&p) else { continue; };
    if bytes.len() <= 8 || bytes.len() > 64 * 1024 || &bytes[..8] != ZMK_MAGIC {
      continue;
    }
    let mut plain = bytes[8..].to_vec();
    for (i, b) in plain.iter_mut().enumerate() {
      *b ^= ZMK_KEY[i & 31];
    }
    let parsed_opt = serde_json::from_slice::<GuideAiKeys>(&plain).ok();
    zeroize_bytes(&mut plain);

    if let Some(parsed) = parsed_opt {
      let clean = sanitize_keys_struct(&parsed);
      if has_any(&clean) {
        let changed = vault.bundled.gemini_key != clean.gemini_key
          || vault.bundled.groq_key != clean.groq_key
          || vault.bundled.openrouter_key != clean.openrouter_key;
        vault.bundled = clean;
        if changed || !dpapi_vault_path().is_file() {
          if write_vault_unlocked(vault).is_err() {
            continue;
          }
        }
        let keep_for_packaging = p.parent().map(is_dev_workspace_dir).unwrap_or(false);
        if !keep_for_packaging {
          wipe_and_delete_file(&p);
        }
      }
    }
  }
}

fn load_effective_vault() -> DpapiKeyVault {
  let _guard = match VAULT_LOCK.lock() {
    Ok(g) => g,
    Err(p) => p.into_inner(),
  };
  let mut vault = read_vault_unlocked();
  sync_zmk_into_dpapi_unlocked(&mut vault);
  vault
}

pub fn init_dpapi_key_vault_once() {
  let _ = load_effective_vault();
  let _ = detect_local_rig_summary();
}

fn status_from_vault(v: &DpapiKeyVault) -> GuideAiKeyStatus {
  GuideAiKeyStatus {
    gemini_set: !v.user.gemini_key.is_empty(),
    groq_set: !v.user.groq_key.is_empty(),
    openrouter_set: !v.user.openrouter_key.is_empty(),
    bundled_ready: has_any(&v.bundled),
  }
}

fn pick_key(transient: &str, user_val: &str, bundled_val: &str) -> String {
  let t = sanitize_api_key(transient);
  if !t.is_empty() {
    return t;
  }
  let u = sanitize_api_key(user_val);
  if !u.is_empty() {
    return u;
  }
  sanitize_api_key(bundled_val)
}

// ======================= PERSISTENT CHATS & MEMORY STORAGE =======================

fn now_sec() -> u64 {
  SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn write_json_atomic<T: Serialize>(path: &Path, val: &T) -> Result<(), String> {
  let bytes = serde_json::to_vec_pretty(val).map_err(|e| e.to_string())?;
  let tmp = path.with_extension("json.tmp");
  {
    let mut f = File::create(&tmp).map_err(|e| e.to_string())?;
    f.write_all(&bytes).map_err(|e| e.to_string())?;
    let _ = f.flush();
  }
  std::fs::rename(&tmp, path).map_err(|e| {
    let _ = std::fs::remove_file(&tmp);
    e.to_string()
  })
}

fn chats_disk_path() -> PathBuf {
  appdata_zmcore_dir().join("guide_chats.json")
}

fn load_chats_disk_unlocked() -> GuideChatsDisk {
  let p = chats_disk_path();
  let read = |path: &Path| {
    std::fs::read_to_string(path)
      .ok()
      .and_then(|raw| serde_json::from_str::<GuideChatsDisk>(&raw).ok())
  };
  let mut disk = read(p.as_path())
    .or_else(|| read(p.with_extension("json.bak").as_path()))
    .unwrap_or_default();
  if disk.profile.rig_summary.trim().is_empty() {
    disk.profile.rig_summary = detect_local_rig_summary().to_string();
  }
  disk.threads.sort_by(|a, b| b.updated_sec.cmp(&a.updated_sec));
  disk
}

fn save_chats_disk_unlocked(disk: &mut GuideChatsDisk) -> Result<(), String> {
  disk.threads.sort_by(|a, b| b.updated_sec.cmp(&a.updated_sec));
  if disk.threads.len() > MAX_THREADS {
    disk.threads.truncate(MAX_THREADS);
  }
  for t in &mut disk.threads {
    if t.messages.len() > MAX_MSGS_PER_THREAD {
      let drop_n = t.messages.len() - MAX_MSGS_PER_THREAD;
      t.messages.drain(0..drop_n);
    }
  }
  let p = chats_disk_path();
  if let Ok(raw) = std::fs::read_to_string(&p) {
    if serde_json::from_str::<GuideChatsDisk>(&raw).is_ok() {
      let _ = std::fs::write(p.with_extension("json.bak"), raw);
    }
  }
  write_json_atomic(&p, disk)
}

// Reads logged playtime / completion status from game_playtime.json (written by #230 Game Watcher)
fn lookup_logged_playtime_summary(game_title: &str) -> String {
  if game_title.trim().is_empty() {
    return String::new();
  }
  let p = appdata_zmcore_dir().join("game_playtime.json");
  let Ok(raw) = std::fs::read_to_string(&p) else { return String::new(); };
  let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else { return String::new(); };
  let Some(arr) = v.get("entries").and_then(|x| x.as_array()) else { return String::new(); };

  let target_norm = norm_tokens(game_title);
  if target_norm.is_empty() {
    return String::new();
  }
  for item in arr {
    let nm = item.get("name").and_then(|x| x.as_str()).unwrap_or("");
    let en = norm_tokens(nm);
    if !en.is_empty() && (en == target_norm || en.contains(&target_norm) || target_norm.contains(&en)) {
      let secs = item.get("total_seconds").and_then(|x| x.as_u64()).unwrap_or(0);
      let fin = item.get("finished").and_then(|x| x.as_bool()).unwrap_or(false);
      if secs >= 60 || fin {
        let hrs = (secs as f64) / 3600.0;
        return if fin {
          format!("ZM Core Game Watcher: {:.1} hours played (Marked Finished).", hrs)
        } else {
          format!("ZM Core Game Watcher: {:.1} hours played so far.", hrs)
        };
      }
    }
  }
  String::new()
}

// ======================= GAME IDENTIFICATION & RAG ROUTER =======================

fn norm_tokens(s: &str) -> String {
  let mut out = String::new();
  let mut gap = false;
  for c in s.chars() {
    if c.is_alphanumeric() {
      if gap && !out.is_empty() {
        out.push(' ');
      }
      gap = false;
      for lc in c.to_lowercase() {
        out.push(lc);
      }
    } else {
      gap = true;
    }
  }
  out
}

fn find_preloaded_entry(raw_name: &str) -> Option<&'static PreloadedGameEntry> {
  // Exact title or alias only, so a different game in the same series never gets the wrong facts.
  const EDITIONS: &[&str] = &[
    " game of the year edition", " goty edition", " digital deluxe edition", " deluxe edition",
    " ultimate edition", " complete edition", " definitive edition", " director s cut",
  ];
  let full = norm_tokens(raw_name);
  let mut n = full.as_str();
  for &e in EDITIONS {
    if let Some(base) = n.strip_suffix(e) {
      n = base;
      break;
    }
  }
  if n.is_empty() {
    return None;
  }
  PRELOADED_GAMES_DB
    .iter()
    .find(|ent| norm_tokens(ent.title) == n || ent.aliases.iter().any(|a| norm_tokens(a) == n))
}

// Identifies the game from explicit selection, question text, preloaded 28-game DB, or user's library
fn identify_game_from_inputs(
  explicit_game: &str,
  question: &str,
  library_games: &[String],
) -> (String, Option<&'static PreloadedGameEntry>) {
  if !explicit_game.trim().is_empty() {
    if let Some(pre) = find_preloaded_entry(explicit_game) {
      return (pre.title.to_string(), Some(pre));
    }
    return (explicit_game.trim().to_string(), None);
  }

  let q_norm = format!(" {} ", norm_tokens(question));

  // 1. Scan preloaded DB aliases (longest alias match wins so "dark souls 3" beats "souls")
  let mut best_pre: Option<(usize, &'static PreloadedGameEntry)> = None;
  for ent in PRELOADED_GAMES_DB {
    for &al in std::iter::once(&ent.title).chain(ent.aliases.iter()) {
      let an = norm_tokens(al);
      if an.len() < 3 {
        continue;
      }
      let padded = format!(" {} ", an);
      if q_norm.contains(&padded) {
        if best_pre.map(|(len, _)| an.len() > len).unwrap_or(true) {
          best_pre = Some((an.len(), ent));
        }
      }
    }
  }
  if let Some((_, pre)) = best_pre {
    return (pre.title.to_string(), Some(pre));
  }

  // 2. Scan user's own installed/offline library titles
  let mut best_lib: Option<(usize, String)> = None;
  for lib_title in library_games {
    let ln = norm_tokens(lib_title);
    if ln.len() < 3 {
      continue;
    }
    let padded = format!(" {} ", ln);
    if q_norm.contains(&padded) {
      if best_lib.as_ref().map(|(len, _)| ln.len() > *len).unwrap_or(true) {
        best_lib = Some((ln.len(), lib_title.trim().to_string()));
      }
    }
  }
  if let Some((_, matched_title)) = best_lib {
    let pre = find_preloaded_entry(&matched_title);
    return (matched_title, pre);
  }

  (String::new(), None)
}

fn is_technical_or_fix_question(question: &str) -> bool {
  // Whole words only: "reach" must not match "eac", "capital" must not match "cap".
  let q = format!(" {} ", norm_tokens(question));
  const TECH_WORDS: &[&str] = &[
    "crash", "crashes", "crashed", "crashing", "fps", "stutter", "stutters", "stuttering", "lag",
    "laggy", "lagging", "freeze", "freezes", "freezing", "black screen", "white screen", "error",
    "errors", "fatal", "save file", "save files", "saves", "save location", "config", "ini",
    "settings", "controller", "controllers", "gamepad", "dualsense", "xbox", "input", "dlss",
    "fsr", "dx11", "dx12", "directx", "vulkan", "ultrawide", "fov", "hz", "audio", "sound",
    "performance", "optimize", "optimization", "anticheat", "anti cheat", "vanguard", "eac",
    "launch", "launching", "wont start", "won t start", "won t launch", "not starting",
    "doesn t start", "borderless", "fullscreen", "vram", "gpu", "cpu", "driver", "drivers",
    "shader", "shaders", "mod", "mods", "fix", "bug", "bugs", "glitch",
  ];
  TECH_WORDS.iter().any(|w| q.contains(&format!(" {} ", w)))
}

fn url_encode_simple(s: &str) -> String {
  let mut out = String::new();
  for b in s.trim().bytes() {
    if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
      out.push(b as char);
    } else if b == b' ' {
      out.push_str("%20");
    } else {
      out.push_str(&format!("%{:02X}", b));
    }
  }
  out
}

fn strip_html_clean(raw: &str) -> String {
  let mut out = String::with_capacity(raw.len());
  let mut in_tag = false;
  for ch in raw.chars() {
    if ch == '<' {
      in_tag = true;
      out.push(' ');
    } else if ch == '>' {
      in_tag = false;
    } else if !in_tag {
      out.push(ch);
    }
  }
  out
    .replace("&amp;", "&")
    .replace("&quot;", "\"")
    .replace("&#x27;", "'")
    .replace("&#39;", "'")
    .replace("&apos;", "'")
    .replace("&lt;", "<")
    .replace("&gt;", ">")
    .replace("&nbsp;", " ")
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ")
}

// Translates PCGamingWiki path templates ({{p|appdata}}, etc.) into real Windows paths
fn clean_pcgw_wikitext(raw: &str) -> String {
  let mut s = raw
    .replace("{{p|appdata}}", "%APPDATA%")
    .replace("{{P|appdata}}", "%APPDATA%")
    .replace("{{p|localappdata}}", "%LOCALAPPDATA%")
    .replace("{{P|localappdata}}", "%LOCALAPPDATA%")
    .replace("{{p|userprofile}}", "%USERPROFILE%")
    .replace("{{p|userprofile\\documents}}", "%USERPROFILE%\\Documents")
    .replace("{{p|userprofile\\saved games}}", "%USERPROFILE%\\Saved Games")
    .replace("{{p|documents}}", "%USERPROFILE%\\Documents")
    .replace("{{p|savedgames}}", "%USERPROFILE%\\Saved Games")
    .replace("{{p|steam}}", "<Steam>")
    .replace("{{p|uid}}", "<UserID>")
    .replace("{{p|game}}", "<GameFolder>")
    .replace("{{p|hkcu}}", "HKCU")
    .replace("{{p|hklm}}", "HKLM");

  // Strip wiki link brackets [[Target|Label]] -> Label and '''bold''' -> bold
  s = s.replace("'''", "").replace("''", "");
  while let Some(start) = s.find("[[") {
    if let Some(rel_end) = s[start + 2..].find("]]") {
      let inner = &s[start + 2..start + 2 + rel_end];
      let shown = inner.rsplit('|').next().unwrap_or(inner).to_string();
      s.replace_range(start..start + 4 + rel_end, &shown);
    } else {
      break;
    }
  }
  s.lines()
    .map(|l| l.trim())
    .filter(|l| !l.is_empty() && !l.starts_with("{{Ref") && !l.starts_with("<!--"))
    .collect::<Vec<_>>()
    .join("\n")
}

// Queries PCGamingWiki MediaWiki JSON API for verified save/config paths and known issue fixes
fn fetch_pcgamingwiki_rag(game_title: &str, pcgw_hint: Option<&str>, question: &str) -> String {
  let target_search = pcgw_hint.unwrap_or(game_title).trim();
  if target_search.is_empty() {
    return String::new();
  }

  // Resolve exact page title via OpenSearch if no exact preloaded title was supplied
  let resolved_page = if let Some(exact) = pcgw_hint {
    exact.to_string()
  } else {
    let os_url = format!(
      "https://www.pcgamingwiki.com/w/api.php?action=opensearch&search={}&limit=1&redirects=resolve&format=json",
      url_encode_simple(target_search)
    );
    let Ok(os_raw) = secure_curl_get(&os_url, 6, 256 * 1024, 2, GUIDE_RAG_UA) else {
      return String::new();
    };
    let Ok(os_val) = serde_json::from_str::<serde_json::Value>(&os_raw) else {
      return String::new();
    };
    os_val
      .get(1)
      .and_then(|a| a.as_array())
      .and_then(|a| a.first())
      .and_then(|x| x.as_str())
      .unwrap_or("")
      .trim()
      .to_string()
  };

  if resolved_page.is_empty() {
    return String::new();
  }

  let parse_url = format!(
    "https://www.pcgamingwiki.com/w/api.php?action=parse&page={}&prop=wikitext&redirects=1&format=json",
    url_encode_simple(&resolved_page)
  );
  let Ok(raw) = secure_curl_get(&parse_url, 8, 1024 * 1024, 2, GUIDE_RAG_UA) else {
    return String::new();
  };
  let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else {
    return String::new();
  };
  let wikitext = v
    .pointer("/parse/wikitext/*")
    .and_then(|x| x.as_str())
    .unwrap_or("");
  if wikitext.is_empty() {
    return String::new();
  }

  let mut collected: Vec<String> = Vec::new();

  // Extract Windows Config & Save data lines
  for marker in ["Game data/config|Windows|", "Game data/saves|Windows|", "Save game data location"] {
    if let Some(pos) = wikitext.find(marker) {
      let snippet: String = wikitext[pos..].chars().take(420).collect();
      let end_line = snippet.split("\n}}").next().unwrap_or(&snippet);
      collected.push(clean_pcgw_wikitext(end_line));
    }
  }

  // Extract ==Issues fixed== & ==Issues unresolved== sections, prioritizing lines matching query keywords
  let q_words: Vec<String> = norm_tokens(question)
    .split_whitespace()
    .filter(|w| w.len() >= 3 && !matches!(*w, "the" | "how" | "why" | "fix" | "for" | "and" | "with" | "game"))
    .map(|s| s.to_string())
    .collect();

  if let Some(iss_pos) = wikitext.find("==Issues") {
    let tail: String = wikitext[iss_pos..].chars().take(7000).collect();
    let cleaned = clean_pcgw_wikitext(&tail);
    let mut best_blocks: Vec<(usize, String)> = Vec::new();
    for sec in cleaned.split("\n===") {
      let block: String = sec.trim().chars().take(650).collect();
      if block.len() < 20 {
        continue;
      }
      let low = block.to_ascii_lowercase();
      let hits = q_words.iter().filter(|w| low.contains(w.as_str())).count();
      best_blocks.push((hits, block));
    }
    best_blocks.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, blk) in best_blocks.into_iter().take(3) {
      collected.push(blk);
    }
  }

  collected
    .join("\n")
    .chars()
    .take(2200)
    .collect()
}

// Queries DuckDuckGo HTML Lite + Wikipedia MediaWiki Search API for walkthrough, quest, boss & build snippets
fn fetch_web_guide_snippets(game_title: &str, question: &str, is_tech: bool) -> String {
  let q_short: String = question.trim().chars().take(150).collect();
  let suffix = if is_tech { "pc fix solution" } else { "guide walkthrough" };
  let full_q = if game_title.is_empty() {
    format!("{} {}", q_short, suffix)
  } else {
    format!("{} {} {}", game_title, q_short, suffix)
  };

  let mut snippets: Vec<String> = Vec::new();

  // 1. DuckDuckGo HTML Lite real search results
  let ddg_url = format!("https://html.duckduckgo.com/html/?q={}", url_encode_simple(&full_q));
  if let Ok(html) = secure_curl_get(&ddg_url, 6, 768 * 1024, 2, GUIDE_RAG_UA) {
    for chunk in html.split("result__snippet").skip(1).take(5) {
      let Some(gt) = chunk.find('>') else { continue; };
      let after = &chunk[gt + 1..];
      let body = after
        .split("</a>")
        .next()
        .unwrap_or(after)
        .split("</div>")
        .next()
        .unwrap_or(after);
      let clean = strip_html_clean(body);
      if clean.len() >= 35 {
        snippets.push(clean.chars().take(320).collect());
      }
    }
    snippets.extend(read_top_result_pages(&html, question));
  }

  // 2. Wikipedia MediaWiki Search fallback/enrichment if DDG returned <2 snippets
  if snippets.len() < 2 {
    let wiki_q = if game_title.is_empty() {
      q_short
    } else {
      format!("{} {}", game_title, q_short)
    };
    let wiki_url = format!(
      "https://en.wikipedia.org/w/api.php?action=query&list=search&srsearch={}&srlimit=3&format=json",
      url_encode_simple(&wiki_q)
    );
    if let Ok(w_raw) = secure_curl_get(&wiki_url, 5, 256 * 1024, 2, GUIDE_RAG_UA) {
      if let Ok(wv) = serde_json::from_str::<serde_json::Value>(&w_raw) {
        if let Some(arr) = wv.pointer("/query/search").and_then(|x| x.as_array()) {
          for item in arr.iter().take(2) {
            let ttl = item.get("title").and_then(|x| x.as_str()).unwrap_or("");
            let sn = strip_html_clean(item.get("snippet").and_then(|x| x.as_str()).unwrap_or(""));
            if !sn.is_empty() {
              snippets.push(format!("{}: {}", ttl, sn).chars().take(300).collect());
            }
          }
        }
      }
    }
  }

  snippets.join("\n- ")
}

fn decode_percent(s: &str) -> String {
  let b = s.as_bytes();
  let mut out: Vec<u8> = Vec::with_capacity(b.len());
  let mut i = 0usize;
  while i < b.len() {
    if b[i] == b'%' && i + 3 <= b.len() {
      let hex = std::str::from_utf8(&b[i + 1..i + 3])
        .ok()
        .and_then(|h| u8::from_str_radix(h, 16).ok());
      if let Some(v) = hex {
        out.push(v);
        i += 3;
        continue;
      }
    }
    out.push(b[i]);
    i += 1;
  }
  String::from_utf8_lossy(&out).into_owned()
}

fn drop_html_block(html: &str, tag: &str) -> String {
  let low = html.to_ascii_lowercase();
  let open = format!("<{}", tag);
  let close = format!("</{}>", tag);
  let mut out = String::with_capacity(html.len());
  let mut pos = 0usize;
  while let Some(rel) = low[pos..].find(&open) {
    let start = pos + rel;
    out.push_str(&html[pos..start]);
    out.push(' ');
    match low[start..].find(&close) {
      Some(e) => pos = start + e + close.len(),
      None => {
        pos = html.len();
        break;
      }
    }
  }
  out.push_str(&html[pos..]);
  out
}

fn best_page_passages(html: &str, words: &[String]) -> String {
  let mut clean = html.to_string();
  for tag in ["script", "style", "noscript", "nav", "footer"] {
    clean = drop_html_block(&clean, tag);
  }
  let text = strip_html_clean(&clean);
  let toks: Vec<&str> = text.split_whitespace().collect();
  let need = words.len().min(2);
  let mut scored: Vec<(usize, usize, String)> = Vec::new();
  for (i, win) in toks.chunks(90).enumerate() {
    let passage = win.join(" ");
    let low = format!(" {} ", norm_tokens(&passage));
    let hits = words.iter().filter(|w| low.contains(&format!(" {} ", w))).count();
    if hits > 0 && hits >= need {
      scored.push((hits, i, passage));
    }
  }
  scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
  scored
    .into_iter()
    .take(2)
    .map(|(_, _, p)| p.chars().take(520).collect::<String>())
    .collect::<Vec<_>>()
    .join(" ... ")
}

// Opens the top two search results and keeps only the passages that match the question.
fn read_top_result_pages(ddg_html: &str, question: &str) -> Vec<String> {
  const STOP: &[&str] = &[
    "the", "how", "why", "what", "where", "when", "who", "which", "for", "and", "with", "game",
    "does", "can", "you", "get", "are", "this", "that", "from",
  ];
  let words: Vec<String> = norm_tokens(question)
    .split_whitespace()
    .filter(|w| w.len() >= 3 && !STOP.contains(w))
    .map(|w| w.to_string())
    .collect();
  if words.is_empty() {
    return Vec::new();
  }

  let mut urls: Vec<String> = Vec::new();
  for chunk in ddg_html.split("uddg=").skip(1) {
    let enc = chunk.split(|c: char| c == '&' || c == '"' || c == '\'').next().unwrap_or("");
    let link = decode_percent(enc);
    let low = link.to_ascii_lowercase();
    let skip = !low.starts_with("https://")
      || low.contains("duckduckgo.com")
      || low.contains("youtube.com")
      || low.contains("reddit.com")
      || low.ends_with(".pdf");
    if skip || urls.contains(&link) {
      continue;
    }
    urls.push(link);
    if urls.len() == 2 {
      break;
    }
  }

  let mut handles = Vec::new();
  for link in urls {
    let page_words = words.clone();
    handles.push(std::thread::spawn(move || -> Option<String> {
      let html = secure_curl_get(&link, 6, 3 * 1024 * 1024, 2, GUIDE_RAG_UA).ok()?;
      let body = best_page_passages(&html, &page_words);
      if body.len() < 40 {
        return None;
      }
      let host = url::Url::parse(&link)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string()))
        .unwrap_or_default();
      Some(format!("[{}] {}", host, body))
    }));
  }
  handles.into_iter().filter_map(|h| h.join().ok().flatten()).collect()
}

// Short follow-ups ("and phase two?") are searched together with the previous question.
fn build_search_question(question: &str, history: &[GuideChatMessage]) -> String {
  const REFS: &[&str] = &[" it ", " that ", " this ", " him ", " her ", " them ", " there "];
  const OPENERS: &[&str] = &[" and ", " also ", " then ", " but ", " what about ", " how about ", " what if "];
  let n = format!(" {} ", norm_tokens(question));
  let count = question.split_whitespace().count();
  let follow_up = count <= 3
    || (count <= 12
      && (REFS.iter().any(|r| n.contains(*r)) || OPENERS.iter().any(|o| n.starts_with(*o))));
  if !follow_up {
    return question.to_string();
  }
  match history.iter().rev().find(|m| m.role == "user") {
    Some(prev) => format!("{} {}", question, prev.text.chars().take(100).collect::<String>()),
    None => question.to_string(),
  }
}

fn rag_cache_path() -> PathBuf {
  appdata_zmcore_dir().join("game_db_cache.json")
}

fn gather_grounded_rag_context(
  game_title: &str,
  preloaded: Option<&'static PreloadedGameEntry>,
  question: &str,
) -> (String, Vec<String>) {
  let mut sections: Vec<String> = Vec::new();
  let mut sources: Vec<String> = Vec::new();
  let is_tech = is_technical_or_fix_question(question);

  // Layer 1: Preloaded Database (0 ms)
  if let Some(pre) = preloaded {
    sources.push("Preloaded Game DB".into());
    sections.push(format!(
      "[VERIFIED GAME PROFILE — {} ({})]\n- Engine & Tech: {}\n- Saves & Configs: {}\n- Verified PC Fixes: {}\n- Core Mechanics: {}",
      pre.title, pre.genre, pre.engine_tech, pre.saves_and_cfg, pre.known_fixes, pre.mechanics_primer
    ));
  }

  // Layer 2: Check 7-Day Disk Cache before live network RAG
  let cache_key = format!(
    "v5|{}|{}|{}",
    norm_tokens(game_title),
    if is_tech { "tech" } else { "guide" },
    norm_tokens(question).chars().take(90).collect::<String>()
  );

  let now = now_sec();
  {
    let _g = RAG_CACHE_LOCK.lock().ok();
    if let Ok(raw) = std::fs::read_to_string(rag_cache_path()) {
      if let Ok(disk) = serde_json::from_str::<RagCacheDisk>(&raw) {
        if let Some(hit) = disk.entries.get(&cache_key) {
          if now.saturating_sub(hit.ts_sec) <= RAG_CACHE_TTL_SECS && !hit.text.is_empty() {
            if !hit.source_tag.is_empty() {
              for t in hit.source_tag.split(',') {
                let st = t.trim();
                if !st.is_empty() && !sources.iter().any(|x| x == st) {
                  sources.push(st.to_string());
                }
              }
            }
            sections.push(hit.text.clone());
            return (sections.join("\n\n"), sources);
          }
        }
      }
    }
  }

  // Live Network RAG (parallel PCGamingWiki + Web Guide Search when needed)
  let want_pcgw = !game_title.is_empty() && is_tech;
  let pcgw_hint_owned = preloaded.map(|p| p.pcgw_title.to_string());

  let h_pcgw = if want_pcgw {
    let gt = game_title.to_string();
    let q_cl = question.to_string();
    Some(std::thread::spawn(move || {
      fetch_pcgamingwiki_rag(&gt, pcgw_hint_owned.as_deref(), &q_cl)
    }))
  } else {
    None
  };

  // FIX #249: the wiki of the game is asked directly. Technical questions go to PCGamingWiki instead.
  let h_wiki = if is_tech || game_title.is_empty() {
    None
  } else {
    let (game, asked) = (game_title.to_string(), question.to_string());
    Some(std::thread::spawn(move || fetch_wiki_passages(&game, &asked)))
  };

  let gt2 = game_title.to_string();
  let q2 = question.to_string();
  let h_web = std::thread::spawn(move || fetch_web_guide_snippets(&gt2, &q2, is_tech));

  let pcgw_txt = h_pcgw.and_then(|h| h.join().ok()).unwrap_or_default();
  let web_txt = h_web.join().unwrap_or_default();
  let wiki_txt = h_wiki.and_then(|h| h.join().ok()).unwrap_or_default();

  let mut live_parts: Vec<String> = Vec::new();
  let mut live_tags: Vec<&str> = Vec::new();

  if !pcgw_txt.is_empty() {
    sources.push("PCGamingWiki".into());
    live_tags.push("PCGamingWiki");
    live_parts.push(format!("[LIVE PCGAMINGWIKI TECHNICAL DATA]\n{}", pcgw_txt));
  }
  if !wiki_txt.is_empty() {
    sources.push("Game Wiki".into());
    live_tags.push("Game Wiki");
    live_parts.push(format!("[PAGES FROM THE WIKI OF THIS GAME]\n{}", wiki_txt));
  }
  if !web_txt.is_empty() {
    sources.push("Live Guide Search".into());
    live_tags.push("Live Guide Search");
    live_parts.push(format!("[LIVE GUIDE & COMMUNITY SNIPPETS]\n- {}", web_txt));
  }

  let live_combined = live_parts.join("\n\n");
  if !live_combined.is_empty() {
    let _g = RAG_CACHE_LOCK.lock().ok();
    let mut disk = std::fs::read_to_string(rag_cache_path())
      .ok()
      .and_then(|r| serde_json::from_str::<RagCacheDisk>(&r).ok())
      .unwrap_or_default();
    if disk.entries.len() >= RAG_CACHE_MAX_ENTRIES {
      disk.entries.retain(|_, v| now.saturating_sub(v.ts_sec) <= RAG_CACHE_TTL_SECS / 2);
      if disk.entries.len() >= RAG_CACHE_MAX_ENTRIES {
        disk.entries.clear();
      }
    }
    disk.entries.insert(
      cache_key,
      RagCacheEntry {
        ts_sec: now,
        text: live_combined.clone(),
        source_tag: live_tags.join(","),
      },
    );
    let _ = write_json_atomic(&rag_cache_path(), &disk);
    sections.push(live_combined);
  }

  (sections.join("\n\n"), sources)
}

// ======================= FIX #249: GAME WIKIS =======================

// Only for games whose wiki has another name than the game.
fn known_wiki_api(title: &str) -> Option<&'static str> {
  Some(match title {
    "Sekiro: Shadows Die Twice" => "https://sekiro-shadows-die-twice.fandom.com/api.php",
    "Dark Souls III" => "https://darksouls.fandom.com/api.php",
    "Armored Core VI: Fires of Rubicon" => "https://armoredcore.fandom.com/api.php",
    "League of Legends" | "Teamfight Tactics" | "Legends of Runeterra" => "https://leagueoflegends.fandom.com/api.php",
    "Ghost of Tsushima" => "https://ghostoftsushima.fandom.com/api.php",
    "Counter-Strike 2" => "https://counterstrike.fandom.com/api.php",
    "Cyberpunk 2077" => "https://cyberpunk.fandom.com/api.php",
    "The Legend of Zelda: Ocarina of Time" => "https://zelda.fandom.com/api.php",
    "Baldur's Gate 3" => "https://bg3.wiki/w/api.php",
    "Red Dead Redemption 2" => "https://reddead.fandom.com/api.php",
    "The Witcher 3: Wild Hunt" => "https://witcher.fandom.com/api.php",
    "Monster Hunter Wilds" => "https://monsterhunter.fandom.com/api.php",
    "Hades II" => "https://hades.fandom.com/api.php",
    t if t.starts_with("God of War") => "https://godofwar.fandom.com/api.php",
    _ => return None,
  })
}

// The addresses to try. "true" means the wiki must first prove that it is about this game.
fn wiki_candidates(game: &str) -> Vec<(String, bool)> {
  if let Some(api) = known_wiki_api(game) {
    return vec![(api.to_string(), false)];
  }
  let words = norm_tokens(game);
  let (compact, dashed) = (words.replace(' ', ""), words.replace(' ', "-"));
  if compact.len() < 3 || dashed.len() > 60 || !dashed.is_ascii() {
    return Vec::new();
  }
  let mut list = vec![
    (format!("https://{}.fandom.com/api.php", dashed), true),
    (format!("https://{}.wiki.gg/api.php", compact), true),
  ];
  if compact != dashed {
    list.push((format!("https://{}.fandom.com/api.php", compact), true));
  }
  list
}

// The wiki that answered for a game, so the others are not asked again.
static WIKI_OF: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

fn wikis_for(game: &str) -> Vec<(String, bool)> {
  let found = WIKI_OF.lock().ok().and_then(|list| list.iter().find(|w| w.0 == game).map(|w| w.1.clone()));
  match found {
    Some(api) => vec![(api, false)],
    None => wiki_candidates(game),
  }
}

fn remember_wiki(game: &str, api: &str) {
  if let Ok(mut list) = WIKI_OF.lock() {
    if !list.iter().any(|w| w.0 == game) {
      list.push((game.to_string(), api.to_string()));
    }
  }
}

// Keeps the words that name something: "How do I beat Malenia?" becomes "malenia".
fn wiki_search_words(question: &str, game: &str) -> Vec<String> {
  const SKIP: &[&str] = &[
    "the", "how", "why", "what", "where", "when", "who", "which", "for", "and", "with", "game", "does", "can",
    "you", "get", "are", "this", "that", "from", "should", "would", "could", "have", "has", "need", "want", "give",
    "tell", "about", "best", "good", "beat", "kill", "defeat", "fight", "find", "use", "make", "build", "boss",
    "guide", "tips", "tip", "help", "next", "step", "spoiler", "free", "after", "before", "location", "located",
    "against", "into", "there", "his", "her", "its", "please", "finished", "finish", "completed", "done", "just", "now",
    "main", "quest", "quests", "mission", "chapter", "chapters", "list", "order",
  ];
  let game_words = norm_tokens(game);
  norm_tokens(question)
    .split_whitespace()
    .filter(|w| w.chars().count() >= 3 && !SKIP.contains(w) && !game_words.split(' ').any(|g| g == *w))
    .take(6)
    .map(|w| w.to_string())
    .collect()
}

// Returns the best two page titles.
fn search_wiki(api: &str, game: &str, must_match: bool, query: &str) -> Option<Vec<String>> {
  let address = format!(
    "{}?action=query&meta=siteinfo&siprop=general&list=search&srlimit=5&srprop=&srsearch={}&format=json",
    api,
    url_encode_simple(query)
  );
  let raw = secure_curl_get(&address, 6, 512 * 1024, 2, GUIDE_RAG_UA).ok()?;
  let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
  let site = norm_tokens(v.pointer("/query/general/sitename").and_then(|x| x.as_str()).unwrap_or(""));
  if must_match && !site.contains(&norm_tokens(game)) {
    return None;
  }
  let mut titles: Vec<String> = v
    .pointer("/query/search")?
    .as_array()?
    .iter()
    .filter_map(|x| x.get("title").and_then(|t| t.as_str()).map(|t| t.to_string()))
    .collect();
  // A page that has the searched name in its title comes first.
  titles.sort_by_key(|t| {
    let title = format!(" {} ", norm_tokens(t));
    std::cmp::Reverse(query.split(' ').filter(|w| title.contains(&format!(" {} ", w))).count())
  });
  titles.truncate(2);
  if titles.is_empty() { None } else { Some(titles) }
}

// FIX #295: words that show which part of a wiki page answers this kind of question.
fn wiki_intent(question: &str) -> &'static [&'static str] {
  let q = format!(" {} ", norm_tokens(question));
  let asks = |list: &[&str]| list.iter().any(|w| q.contains(&format!(" {} ", w)));
  if asks(&["next"]) && asks(&["quest", "chapter", "mission", "order"]) {
    &["previous", "next", "followed", "following", "preceded", "after", "chapter", "quest", "main"]
  } else if asks(&["beat", "kill", "defeat", "fight", "dodge", "strategy", "boss"]) {
    &["strategy", "strategies", "attack", "attacks", "dodge", "dodging", "phase", "weak", "weakness", "stagger", "avoid", "vulnerable"]
  } else if asks(&["where", "find", "get", "location", "located", "unlock", "reach"]) {
    &["location", "found", "located", "obtained", "drops", "dropped", "chest", "near", "sold", "merchant", "reward", "unlocked"]
  } else if asks(&["build", "stats", "weapon", "armor", "upgrade", "best", "level"]) {
    &["scaling", "damage", "requirements", "stats", "strength", "dexterity", "effect", "upgrade", "passive", "recommended"]
  } else {
    &[]
  }
}

fn wiki_passages(html: &str, words: &[String], intent: &[&str]) -> String {
  let mut clean = html.to_string();
  for tag in ["script", "style", "noscript", "aside", "nav"] {
    // The info box of a quest page names the previous and the next quest.
    if tag == "aside" && intent.contains(&"previous") {
      continue;
    }
    clean = drop_html_block(&clean, tag);
  }
  let text = strip_html_clean(&clean);
  let tokens: Vec<&str> = text.split_whitespace().collect();
  let mut parts: Vec<(usize, usize, String)> = tokens
    .chunks(110)
    .enumerate()
    .map(|(i, part)| {
      let passage = part.join(" ");
      let low = format!(" {} ", norm_tokens(&passage));
      let has = |w: &str| low.contains(&format!(" {} ", w));
      let score = words.iter().filter(|w| has(w.as_str())).count() * 2 + intent.iter().filter(|w| has(w)).count();
      (score, i, passage)
    })
    .filter(|p| p.0 > 0)
    .collect();
  parts.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
  parts.truncate(3);
  parts.sort_by_key(|p| p.1);
  parts.iter().map(|p| p.2.chars().take(700).collect::<String>()).collect::<Vec<_>>().join(" ... ")
}

fn read_wiki_page(api: &str, title: &str, words: &[String], intent: &[&str]) -> Option<String> {
  let address = format!(
    "{}?action=parse&prop=text&redirects=1&disablelimitreport=1&format=json&page={}",
    api,
    url_encode_simple(title)
  );
  let raw = secure_curl_get(&address, 8, 4 * 1024 * 1024, 2, GUIDE_RAG_UA).ok()?;
  let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
  let body = wiki_passages(v.pointer("/parse/text/*")?.as_str()?, words, intent);
  if body.len() < 40 {
    return None;
  }
  let host = url::Url::parse(api).ok()?.host_str()?.to_string();
  Some(format!("[{} - {}] {}", host, title, body))
}

fn fetch_wiki_passages(game: &str, question: &str) -> String {
  let words = wiki_search_words(question, game);
  if words.is_empty() {
    return String::new();
  }
  let intent = wiki_intent(question);
  let mut queries = vec![words.join(" ")];
  if words.len() > 1 {
    // Wikis want every word on the page, so the longest word alone is the second try.
    if let Some(longest) = words.iter().max_by_key(|w| w.len()) {
      queries.push(longest.clone());
    }
  }
  for query in queries {
    let searches: Vec<_> = wikis_for(game)
      .into_iter()
      .map(|(api, must_match)| {
        let (game, query) = (game.to_string(), query.clone());
        std::thread::spawn(move || search_wiki(&api, &game, must_match, &query).map(|titles| (api, titles)))
      })
      .collect();
    let Some((api, titles)) = searches.into_iter().find_map(|h| h.join().ok().flatten()) else { continue; };
    remember_wiki(game, &api);
    let pages: Vec<_> = titles
      .into_iter()
      .map(|title| {
        let (api, words) = (api.clone(), words.clone());
        std::thread::spawn(move || read_wiki_page(&api, &title, &words, intent))
      })
      .collect();
    let text = pages.into_iter().filter_map(|h| h.join().ok().flatten()).collect::<Vec<_>>().join("\n");
    if !text.is_empty() {
      return text;
    }
  }
  String::new()
}

// ======================= FIX #250: NAME CHECK =======================

fn note_unconfirmed_name(run: &mut Vec<&str>, known: &str, found: &mut Vec<String>) {
  const LINKS: &[&str] = &["of", "the", "and"];
  const COMMON: &[&str] = &[
    "windows", "nvidia", "amd", "intel", "control", "panel", "device", "manager", "steam", "settings", "graphics",
    "directx", "game", "mode", "step", "tip", "tips", "quick", "early", "late", "final", "key", "best", "option",
    "phase", "boss", "build", "stats", "what", "how", "why", "when", "where", "to", "do", "the", "of", "and", "you",
    "your", "note", "important", "general", "advice", "summary", "next", "steps", "first", "second", "third",
  ];
  while run.last().map(|w| LINKS.contains(w)).unwrap_or(false) {
    run.pop();
  }
  let words = std::mem::take(run);
  let is_known = |part: &[&str]| {
    let name = norm_tokens(&part.join(" "));
    !name.is_empty() && known.contains(&format!(" {} ", name))
  };
  let capitals = words.iter().filter(|w| !LINKS.contains(w)).count();
  let all_common = words.iter().all(|w| COMMON.contains(&w.to_lowercase().as_str()));
  // The first word can simply be the start of the sentence, as in "Equip Rivers of Blood".
  if capitals < 2 || all_common || is_known(&words) || is_known(&words[1..]) {
    return;
  }
  let name = words.join(" ");
  if found.len() < 8 && !found.contains(&name) {
    found.push(name);
  }
}

// FIX #296: "**Stagger Lock:** Use heavy weapons" starts with a heading, not with the name of an item.
// A heading with at least two unusual words, such as "Rivers of Blood:", is still checked.
fn without_heading(line: &str) -> &str {
  const GUIDE_WORDS: &[&str] = &[
    "the", "and", "for", "with", "your", "her", "his", "its", "from", "when", "how", "why", "what", "not", "use", "using",
    "stagger", "staggering", "lock", "heavy", "light", "advantage", "punish", "punishing", "recovery", "avoid", "avoiding",
    "slow", "fast", "spell", "spells", "aows", "skill", "skills", "attack", "attacks", "phase", "opening", "openings",
    "handling", "exploit", "greed", "greedy", "option", "distance", "shield", "block", "blocking", "strategy", "strategies",
    "tactics", "tip", "tips", "preparation", "recommended", "gear", "weapon", "weapons", "armor", "build", "builds", "stats",
    "level", "levels", "summon", "summons", "summoning", "spirit", "spirits", "location", "rewards", "reward", "weakness",
    "weaknesses", "damage", "status", "effects", "effect", "bleed", "frost", "poison", "rot", "fire", "magic", "holy",
    "lightning", "jump", "jumping", "dodge", "dodging", "roll", "rolling", "timing", "positioning", "safe", "windows",
    "window", "key", "core", "general", "early", "late", "game", "boss", "fight", "final", "quick", "summary", "steps",
    "step", "next", "best", "good", "important", "notes", "note", "keep", "stay", "patient", "patience", "aggressive",
    "defensive", "offensive", "close", "range", "ranged", "melee", "healing", "heal", "health", "stamina", "control",
    "crowd", "mechanics", "mechanic", "basics", "basic", "advanced", "common", "mistakes", "mistake", "settings",
    "parry", "parrying", "flame", "wave", "ground", "slam", "strike", "sweep", "sweeping", "interrupt", "upgrade", "leave",
    "enter", "return", "meet", "complete", "gather", "trial", "chapter", "quest", "objective", "objectives", "save",
  ];
  let is_title = line.trim_start().starts_with('#');
  let text = line.trim_start_matches(|c: char| {
    c.is_whitespace() || c.is_ascii_digit() || matches!(c, '.' | '-' | '*' | '#' | '\u{2022}')
  });
  let (heading, rest) = if is_title {
    (text, "")
  } else {
    let end = [":", " - ", " \u{2013} ", " \u{2014} "]
      .iter()
      .filter_map(|mark| text.find(*mark).map(|at| (at, mark.len())))
      .min();
    match end {
      Some((at, len)) if text[..at].split_whitespace().count() <= 8 => (&text[..at], &text[at + len..]),
      _ => return line,
    }
  };
  let words = norm_tokens(heading);
  let unusual = words.split_whitespace().filter(|w| w.chars().count() > 2 && !GUIDE_WORDS.contains(w)).count();
  if unusual >= 2 { line } else { rest }
}

// Names of two or more words that appear nowhere in the reference text.
fn unconfirmed_names(answer: &str, known: &str) -> Vec<String> {
  let known = format!(" {} ", norm_tokens(known));
  let mut found = Vec::new();
  for line in answer.lines() {
    let line = without_heading(line);
    let mut run: Vec<&str> = Vec::new();
    for word in line.split_whitespace() {
      let core = word.trim_matches(|c: char| !c.is_alphanumeric());
      if word.starts_with(|c: char| !c.is_alphanumeric()) {
        note_unconfirmed_name(&mut run, &known, &mut found);
      }
      let capital = core.chars().next().map(|c| c.is_uppercase()).unwrap_or(false);
      if capital || (!run.is_empty() && matches!(core, "of" | "the" | "and")) {
        run.push(core);
      } else {
        note_unconfirmed_name(&mut run, &known, &mut found);
      }
      if word.ends_with(|c: char| !c.is_alphanumeric()) {
        note_unconfirmed_name(&mut run, &known, &mut found);
      }
    }
    note_unconfirmed_name(&mut run, &known, &mut found);
  }
  found
}

// "Surviving Waterfowl Dance" is about "Waterfowl Dance".
fn without_verb(name: &str) -> &str {
  const VERBS: &[&str] = &[
    "use", "equip", "get", "take", "avoid", "punish", "dodge", "dodging", "find", "survive", "surviving", "defeat",
    "beat", "try", "bring", "kill", "reach", "visit", "craft", "throw", "start", "enter", "upgrade", "using", "beating",
  ];
  match name.split_once(' ') {
    Some((first, rest)) if VERBS.contains(&first.to_lowercase().as_str()) => rest,
    _ => name,
  }
}

// None means that this wiki did not answer or is about another game.
fn wiki_has_name(api: &str, game: &str, must_match: bool, name: &str) -> Option<bool> {
  let address = format!(
    "{}?action=query&meta=siteinfo&siprop=general&list=search&srlimit=5&srprop=snippet&srsearch={}&format=json",
    api,
    url_encode_simple(name)
  );
  let raw = secure_curl_get(&address, 6, 512 * 1024, 2, GUIDE_RAG_UA).ok()?;
  let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
  let site = norm_tokens(v.pointer("/query/general/sitename").and_then(|x| x.as_str()).unwrap_or(""));
  if must_match && !site.contains(&norm_tokens(game)) {
    return None;
  }
  let wanted = format!(" {} ", norm_tokens(name));
  let hits = v.pointer("/query/search")?.as_array()?;
  Some(hits.iter().any(|hit| {
    ["title", "snippet"].iter().any(|key| {
      let text = hit.get(*key).and_then(|x| x.as_str()).unwrap_or("");
      format!(" {} ", norm_tokens(&strip_html_clean(text))).contains(&wanted)
    })
  }))
}

// FIX #293: asks the wiki of the game about every unknown name. None means that no wiki answered.
fn names_missing_in_wiki(game: &str, names: &[String]) -> Option<Vec<String>> {
  let checks: Vec<_> = names
    .iter()
    .map(|name| {
      let (game, name) = (game.to_string(), without_verb(name).to_string());
      std::thread::spawn(move || {
        wikis_for(&game).into_iter().find_map(|(api, must_match)| wiki_has_name(&api, &game, must_match, &name))
      })
    })
    .collect();
  let mut answered = false;
  let mut missing = Vec::new();
  for (name, check) in names.iter().zip(checks) {
    if let Some(is_there) = check.join().ok().flatten() {
      answered = true;
      if !is_there {
        missing.push(name.clone());
      }
    }
  }
  if answered { Some(missing) } else { None }
}

// ======================= FIX #251: WRONG ANSWERS =======================

fn wrong_answers_path() -> PathBuf {
  appdata_zmcore_dir().join("guide_wrong_answers.json")
}

fn read_wrong_answers() -> Vec<WrongAnswer> {
  std::fs::read_to_string(wrong_answers_path())
    .ok()
    .and_then(|raw| serde_json::from_str(&raw).ok())
    .unwrap_or_default()
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub(crate) struct GuideBackupBundle {
  pub chats: Option<serde_json::Value>,
  pub player_notes_txt: Option<String>,
  pub wrong_answers: Option<serde_json::Value>,
}

// FIX #299: export and restore Guide AI chats, progress memory, imported .txt notes, and wrong-answer log
// (never exports DPAPI API keys).
pub(crate) fn sanitize_guide_chats_value(val: &serde_json::Value) -> Result<serde_json::Value, String> {
  let mut disk: GuideChatsDisk = serde_json::from_value(val.clone())
    .map_err(|_| "Guide AI chat data in backup could not be read.".to_string())?;
  disk.profile.player_name = disk.profile.player_name.trim().chars().filter(|c| !c.is_control()).take(40).collect();
  disk.profile.rig_summary = disk.profile.rig_summary.trim().chars().filter(|c| !c.is_control()).take(240).collect();
  disk.profile.playstyle_note = disk.profile.playstyle_note.trim().chars().filter(|c| !c.is_control()).take(320).collect();
  disk.profile.notes_name = disk
    .profile
    .notes_name
    .trim()
    .chars()
    .filter(|c| !c.is_control() && !matches!(*c, '\\' | '/' | ':'))
    .take(120)
    .collect();
  let mut clean_notes_map = HashMap::new();
  for (k, v) in disk.profile.game_notes.into_iter().take(200) {
    let ck: String = k.trim().chars().filter(|c| !c.is_control()).take(MAX_GAME_CHARS).collect();
    let cv: String = v.trim().chars().filter(|c| !c.is_control()).take(450).collect();
    if !ck.is_empty() && !cv.is_empty() {
      clean_notes_map.insert(ck, cv);
    }
  }
  disk.profile.game_notes = clean_notes_map;
  let mut clean_prog_map = HashMap::new();
  for (k, v) in disk.profile.game_progress.into_iter().take(200) {
    let ck: String = k.trim().chars().filter(|c| !c.is_control()).take(MAX_GAME_CHARS).collect();
    let cv: String = v.trim().chars().filter(|c| !c.is_control()).take(160).collect();
    if !ck.is_empty() && !cv.is_empty() {
      clean_prog_map.insert(ck, cv);
    }
  }
  disk.profile.game_progress = clean_prog_map;
  disk.threads.truncate(MAX_THREADS);
  for t in &mut disk.threads {
    t.id = t.id.trim().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').take(60).collect();
    t.title = t.title.trim().chars().filter(|c| !c.is_control()).take(120).collect();
    t.game = t.game.trim().chars().filter(|c| !c.is_control()).take(MAX_GAME_CHARS).collect();
    if t.messages.len() > MAX_MSGS_PER_THREAD {
      let drop_n = t.messages.len() - MAX_MSGS_PER_THREAD;
      t.messages.drain(0..drop_n);
    }
    for m in &mut t.messages {
      m.role = if m.role == "user" { "user".into() } else { "bot".into() };
      m.text = m.text.chars().take(9000).collect();
      m.meta = m.meta.chars().filter(|c| !c.is_control()).take(300).collect();
    }
  }
  disk.threads.retain(|t| !t.id.is_empty());
  serde_json::to_value(&disk).map_err(|e| e.to_string())
}

pub(crate) fn export_guide_for_backup() -> GuideBackupBundle {
  let _cg = match CHATS_LOCK.lock() {
    Ok(g) => g,
    Err(p) => p.into_inner(),
  };
  let disk = load_chats_disk_unlocked();
  let notes_txt = std::fs::metadata(notes_path())
    .ok()
    .filter(|m| m.is_file() && m.len() <= MAX_NOTES_BYTES)
    .and_then(|_| std::fs::read_to_string(notes_path()).ok());
  let wrong = read_wrong_answers();
  GuideBackupBundle {
    chats: serde_json::to_value(&disk).ok(),
    player_notes_txt: notes_txt,
    wrong_answers: serde_json::to_value(&wrong).ok(),
  }
}

pub(crate) fn restore_guide_from_backup(bundle: &GuideBackupBundle) -> Result<(), String> {
  let _cg = match CHATS_LOCK.lock() {
    Ok(g) => g,
    Err(p) => p.into_inner(),
  };
  let mut disk_opt: Option<GuideChatsDisk> = match bundle.chats.as_ref() {
    Some(v) => {
      let clean_v = sanitize_guide_chats_value(v)?;
      Some(serde_json::from_value(clean_v).map_err(|e| e.to_string())?)
    }
    None => None,
  };
  if let Some(ref raw_notes) = bundle.player_notes_txt {
    if raw_notes.trim().is_empty() {
      let _ = std::fs::remove_file(notes_path());
      if let Some(ref mut d) = disk_opt {
        d.profile.notes_name.clear();
        d.profile.notes_chars = 0;
      }
    } else {
      let capped: String = raw_notes.replace("\r\n", "\n").chars().take(MAX_NOTES_BYTES as usize).collect();
      std::fs::write(notes_path(), &capped).map_err(|e| e.to_string())?;
      if let Some(ref mut d) = disk_opt {
        d.profile.notes_chars = capped.chars().count();
        if d.profile.notes_name.is_empty() {
          d.profile.notes_name = "player_notes.txt".into();
        }
      }
    }
  }
  if let Some(mut d) = disk_opt {
    if d.profile.rig_summary.trim().is_empty() {
      d.profile.rig_summary = detect_local_rig_summary().to_string();
    }
    save_chats_disk_unlocked(&mut d)?;
  }
  if let Some(ref wv) = bundle.wrong_answers {
    let mut list: Vec<WrongAnswer> = serde_json::from_value(wv.clone())
      .map_err(|_| "Wrong-answers list in backup could not be read.".to_string())?;
    list.truncate(200);
    for w in &mut list {
      w.game = w.game.trim().chars().filter(|c| !c.is_control()).take(MAX_GAME_CHARS).collect();
      w.question = w.question.chars().take(MAX_QUESTION_CHARS).collect();
      w.answer = w.answer.chars().take(9000).collect();
      w.meta = w.meta.chars().filter(|c| !c.is_control()).take(300).collect();
    }
    write_json_atomic(&wrong_answers_path(), &list)?;
  }
  Ok(())
}

// ======================= FIX #292: IMPORTED NOTES =======================

const MAX_NOTES_BYTES: u64 = 2 * 1024 * 1024;
const MAX_NOTES_IN_PROMPT: usize = 3500;

fn notes_path() -> PathBuf {
  appdata_zmcore_dir().join("guide_player_notes.txt")
}

// Reads UTF-8 and the "Unicode" format of older Notepad versions.
fn decode_text_file(bytes: &[u8]) -> Result<String, String> {
  let text = if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
    let units: Vec<u16> = rest.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    String::from_utf16_lossy(&units)
  } else {
    let rest = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(rest) {
      Ok(text) => text.to_string(),
      Err(_) => return Err("This file has an old text format. In Notepad, use Save As with UTF-8, then import it again.".into()),
    }
  };
  if text.trim().is_empty() {
    return Err("This file is empty.".into());
  }
  Ok(text.replace("\r\n", "\n"))
}

fn note_blocks(text: &str) -> Vec<String> {
  let mut blocks = Vec::new();
  let mut block = String::new();
  for line in text.lines() {
    for part in line.trim_end().chars().collect::<Vec<_>>().chunks(700) {
      block.extend(part);
      block.push('\n');
      if block.chars().count() >= 700 {
        blocks.push(std::mem::take(&mut block));
      }
    }
    if line.trim().is_empty() && block.chars().count() >= 200 {
      blocks.push(std::mem::take(&mut block));
    }
  }
  if !block.trim().is_empty() {
    blocks.push(block);
  }
  blocks
}

// A short file is used completely. From a long one: the start, and the parts that fit the question.
fn pick_notes(text: &str, asked: &str) -> String {
  if text.chars().count() <= MAX_NOTES_IN_PROMPT {
    return text.trim().to_string();
  }
  let blocks = note_blocks(text);
  let Some(start) = blocks.first() else { return String::new(); };
  let asked = norm_tokens(asked);
  let words: Vec<&str> = asked.split_whitespace().filter(|w| w.chars().count() >= 4).collect();
  let mut scored: Vec<(usize, usize)> = blocks
    .iter()
    .enumerate()
    .skip(1)
    .map(|(i, b)| {
      let block = format!(" {} ", norm_tokens(b));
      (words.iter().filter(|w| block.contains(&format!(" {} ", w))).count(), i)
    })
    .filter(|s| s.0 > 0)
    .collect();
  scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
  let mut size = start.chars().count();
  let mut picked = vec![0usize];
  for (_, i) in scored {
    let len = blocks[i].chars().count();
    if size + len <= MAX_NOTES_IN_PROMPT {
      size += len;
      picked.push(i);
    }
  }
  picked.sort_unstable();
  picked.iter().map(|&i| blocks[i].trim()).collect::<Vec<_>>().join("\n...\n")
}

// ======================= FIX #252 / #253: PROGRESS AND SCREENSHOT =======================

// FIX #297: these questions only make sense together with the saved progress.
fn asks_what_is_next(question: &str) -> bool {
  let q = format!(" {} ", norm_tokens(question));
  [" next ", " what now ", " after this ", " after that ", " where do i go ", " what should i do ", " what do i do ", " continue "]
    .iter()
    .any(|w| q.contains(w))
}

fn progress_rule(progress: Option<&String>, allow_spoilers: bool) -> String {
  let Some(reached) = progress.filter(|p| !p.trim().is_empty()) else { return String::new(); };
  let limit = if allow_spoilers {
    "Do not recommend gear, skills or areas that the player cannot reach yet."
  } else {
    "Do not name bosses, areas, characters, gear or story events that come later. If the answer needs one, only say that it comes later."
  };
  format!("\nPLAYER PROGRESS: The player has reached: {}. {}", reached, limit)
}

fn clean_picture(raw: &str) -> Result<String, String> {
  let data = raw.strip_prefix("data:image/jpeg;base64,").ok_or("The screenshot has a wrong format.")?;
  let valid = data.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
  if data.is_empty() || data.len() > 4_000_000 || !valid {
    return Err("The screenshot is too large or damaged.".into());
  }
  Ok(data.to_string())
}

// ======================= MULTI-TURN AI PROVIDERS =======================

fn extract_openai_content(raw: &str) -> Result<String, String> {
  let v: serde_json::Value = serde_json::from_str(raw).map_err(|_| "Invalid JSON response.".to_string())?;
  if let Some(err) = v.get("error") {
    if !err.is_null() {
      let msg = err
        .get("message")
        .and_then(|x| x.as_str())
        .or_else(|| err.as_str())
        .unwrap_or("API error");
      return Err(msg.chars().take(140).collect());
    }
  }
  let txt = v
    .pointer("/choices/0/message/content")
    .and_then(|x| x.as_str())
    .or_else(|| v.pointer("/choices/0/text").and_then(|x| x.as_str()))
    .unwrap_or("")
    .trim();
  if txt.is_empty() {
    Err("Empty response.".into())
  } else {
    Ok(txt.chars().take(9000).collect())
  }
}

fn build_openai_messages(
  sys_prompt: &str,
  history: &[GuideChatMessage],
  final_user_prompt: &str,
) -> Vec<serde_json::Value> {
  let mut msgs = Vec::with_capacity(history.len() + 2);
  msgs.push(serde_json::json!({ "role": "system", "content": sys_prompt }));
  let start = history.len().saturating_sub(HISTORY_CONTEXT_TURNS);
  for m in &history[start..] {
    let role = if m.role == "user" { "user" } else { "assistant" };
    let clean: String = m.text.trim().chars().take(1800).collect();
    if !clean.is_empty() {
      msgs.push(serde_json::json!({ "role": role, "content": clean }));
    }
  }
  msgs.push(serde_json::json!({ "role": "user", "content": final_user_prompt }));
  msgs
}

fn call_openai_compat_chat(
  url: &str,
  model: &str,
  sys_prompt: &str,
  history: &[GuideChatMessage],
  final_user_prompt: &str,
  bearer: Option<&str>,
  extra: &[(&str, &str)],
  max_sec: u32,
  image: Option<&str>,
) -> Result<String, String> {
  let mut messages = build_openai_messages(sys_prompt, history, final_user_prompt);
  if let (Some(data), Some(last)) = (image, messages.last_mut()) {
    last["content"] = serde_json::json!([
      { "type": "text", "text": final_user_prompt },
      { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{}", data) } }
    ]);
  }
  let body = serde_json::json!({ "model": model, "messages": messages, "temperature": 0.25 }).to_string();

  let mut hdrs: Vec<(&str, &str)> = Vec::with_capacity(extra.len() + 1);
  let auth_val = bearer
    .map(sanitize_api_key)
    .filter(|k| !k.is_empty())
    .map(|k| format!("Bearer {}", k));
  if let Some(ref av) = auth_val {
    hdrs.push(("Authorization", av.as_str()));
  }
  for &(k, v) in extra {
    hdrs.push((k, v));
  }

  let raw = secure_curl_post_json(url, &body, &hdrs, max_sec, MAX_AI_REPLY_BYTES)?;
  extract_openai_content(&raw)
}

// Coalesces consecutive turns so Gemini's strict alternating user/model requirement never throws 400
fn build_gemini_contents(history: &[GuideChatMessage], final_user_prompt: &str) -> Vec<serde_json::Value> {
  let mut turns: Vec<(&str, String)> = Vec::new();
  let start = history.len().saturating_sub(HISTORY_CONTEXT_TURNS);
  for m in &history[start..] {
    let g_role = if m.role == "user" { "user" } else { "model" };
    let clean: String = m.text.trim().chars().take(1800).collect();
    if clean.is_empty() {
      continue;
    }
    if turns.is_empty() && g_role == "model" {
      continue; // Gemini requires conversation to open with a user turn
    }
    if let Some(last) = turns.last_mut() {
      if last.0 == g_role {
        last.1.push_str("\n\n");
        last.1.push_str(&clean);
        continue;
      }
    }
    turns.push((g_role, clean));
  }

  if let Some(last) = turns.last_mut() {
    if last.0 == "user" {
      last.1.push_str("\n\n");
      last.1.push_str(final_user_prompt);
    } else {
      turns.push(("user", final_user_prompt.to_string()));
    }
  } else {
    turns.push(("user", final_user_prompt.to_string()));
  }

  turns
    .into_iter()
    .map(|(role, txt)| serde_json::json!({ "role": role, "parts": [{ "text": txt }] }))
    .collect()
}

fn call_gemini_chat(
  api_key: &str,
  model: &str,
  sys_prompt: &str,
  history: &[GuideChatMessage],
  final_user_prompt: &str,
  image: Option<&str>,
) -> Result<String, String> {
  let clean_key = sanitize_api_key(api_key);
  if clean_key.is_empty() {
    return Err("Empty Gemini key.".into());
  }
  let url = format!(
    "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
    model
  );
  // 3.8 Flash thinks at "medium" by default, which can outlast the time limit. "low" answers sooner.
  let mut gen_cfg = serde_json::json!({ "temperature": 0.25 });
  if model.starts_with("gemini-3.8") || model.starts_with("gemini-3.6") {
    gen_cfg["thinkingConfig"] = serde_json::json!({ "thinkingLevel": "low" });
  }
  let mut contents = build_gemini_contents(history, final_user_prompt);
  if let (Some(data), Some(last)) = (image, contents.last_mut()) {
    if let Some(parts) = last["parts"].as_array_mut() {
      parts.push(serde_json::json!({ "inline_data": { "mime_type": "image/jpeg", "data": data } }));
    }
  }
  let body = serde_json::json!({
    "system_instruction": { "parts": [{ "text": sys_prompt }] },
    "contents": contents,
    "generationConfig": gen_cfg
  })
  .to_string();

  let raw = secure_curl_post_json(
    &url,
    &body,
    &[("x-goog-api-key", clean_key.as_str())],
    30,
    MAX_AI_REPLY_BYTES,
  )?;
  let v: serde_json::Value = serde_json::from_str(&raw).map_err(|_| "Invalid Gemini JSON.".to_string())?;
  if let Some(msg) = v.pointer("/error/message").and_then(|x| x.as_str()) {
    return Err(msg.chars().take(140).collect());
  }
  let joined: String = v
    .pointer("/candidates/0/content/parts")
    .and_then(|x| x.as_array())
    .map(|parts| {
      parts
        .iter()
        .filter(|p| !p.get("thought").and_then(|t| t.as_bool()).unwrap_or(false))
        .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
        .collect::<String>()
    })
    .unwrap_or_default();
  let txt = joined.trim();
  if txt.is_empty() {
    Err("Gemini returned empty text or hit quota.".into())
  } else {
    Ok(txt.chars().take(9000).collect())
  }
}

fn try_local_ollama_chat(
  sys_prompt: &str,
  history: &[GuideChatMessage],
  final_user_prompt: &str,
) -> Option<(String, String)> {
  let addr = SocketAddr::from(([127, 0, 0, 1], 11434));
  if TcpStream::connect_timeout(&addr, Duration::from_millis(80)).is_err() {
    return None;
  }
  if !Path::new(SYS32_CURL).is_file() {
    return None;
  }
  let tags_child = clean_command(SYS32_CURL)
    .args([
      "-s",
      "--noproxy",
      "*",
      "--max-redirs",
      "0",
      "--max-time",
      "2",
      "--max-filesize",
      "262144",
      "--",
      "http://127.0.0.1:11434/api/tags",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .creation_flags(NO_WIN)
    .spawn()
    .ok()?;
  assign_child_to_network_job(&tags_child);
  let tags_out = tags_child.wait_with_output().ok()?;
  if !tags_out.status.success() {
    return None;
  }
  let tv: serde_json::Value = serde_json::from_slice(&tags_out.stdout).ok()?;
  let model = tv.pointer("/models/0/name").and_then(|x| x.as_str())?.trim().to_string();
  if model.is_empty() {
    return None;
  }

  let body = serde_json::json!({
    "model": model,
    "messages": build_openai_messages(sys_prompt, history, final_user_prompt),
    "stream": false
  })
  .to_string();

  let mut child = clean_command(SYS32_CURL)
    .args([
      "-s",
      "--noproxy",
      "*",
      "--max-redirs",
      "0",
      "--max-time",
      "28",
      "--max-filesize",
      "2097152",
      "-X",
      "POST",
      "-H",
      "Content-Type: application/json",
      "--data-binary",
      "@-",
      "--",
      "http://127.0.0.1:11434/v1/chat/completions",
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .creation_flags(NO_WIN)
    .spawn()
    .ok()?;
  assign_child_to_network_job(&child);
  if let Some(mut stdin) = child.stdin.take() {
    let _ = stdin.write_all(body.as_bytes());
  }
  let out = child.wait_with_output().ok()?;
  if !out.status.success() {
    return None;
  }
  let ans = extract_openai_content(&String::from_utf8_lossy(&out.stdout)).ok()?;
  Some((format!("Local Ollama ({})", model), ans))
}

// FIX #294/#296: a model that is too slow or too busy is left out for 10 minutes.
const MODEL_PAUSE: Duration = Duration::from_secs(10 * 60);
static PAUSED_MODELS: Mutex<Vec<(String, std::time::Instant)>> = Mutex::new(Vec::new());

fn is_paused(label: &str) -> bool {
  // The last model of each provider is always tried, so there is always someone to ask.
  if matches!(label, "Gemini 3.5 Flash-Lite" | "Groq Qwen 3.8 27B" | "OpenRouter Gemma 4 Free") {
    return false;
  }
  PAUSED_MODELS
    .lock()
    .map(|list| list.iter().any(|m| m.0 == label && m.1.elapsed() < MODEL_PAUSE))
    .unwrap_or(false)
}

// FIX #294/#296/#304: pause non-fallback models for 10 minutes on timeouts, overload, 429 rate/quota limits,
// or 404/unavailable errors (never on invalid API keys).
fn model_failed(label: &str, error: &str) -> String {
  let low = error.to_ascii_lowercase();
  let auth_err = low.contains("invalid key")
    || low.contains("api key not valid")
    || low.contains("invalid api key")
    || low.contains("incorrect api key")
    || low.contains("unauthorized");
  if auth_err {
    return format!("{}: {}", label, error);
  }
  let slow = error.contains("(28)") || low.contains("timed out") || low.contains("timeout");
  let busy = low.contains("high demand")
    || low.contains("overloaded")
    || low.contains("temporarily unavailable")
    || low.contains("service unavailable")
    || low.contains("http 503");
  let quota = low.contains("rate limit")
    || low.contains("too many requests")
    || low.contains("resource has been exhausted")
    || low.contains("exceeded your current quota")
    || low.contains("quota exceeded")
    || low.contains("http 429")
    || low.contains("status 429");
  let missing = low.contains("is not found")
    || low.contains("not found for api version")
    || low.contains("does not exist")
    || low.contains("no endpoints found")
    || low.contains("no longer available")
    || low.contains("decommissioned")
    || low.contains("deprecated")
    || low.contains("not supported for generatecontent")
    || low.contains("http 404");
  let reason = if slow {
    "too slow"
  } else if busy {
    "too busy"
  } else if quota {
    "at its free limit"
  } else if missing {
    "unavailable"
  } else {
    return format!("{}: {}", label, error);
  };
  if let Ok(mut list) = PAUSED_MODELS.lock() {
    list.retain(|m| m.0 != label);
    list.push((label.to_string(), std::time::Instant::now()));
  }
  format!("{}, which was {}", label, reason)
}

// Tries the free models one after another and returns (model, answer). Pictures only go to models that can see them.
fn ask_best_model(
  keys: &GuideAiKeys,
  sys_prompt: &str,
  history: &[GuideChatMessage],
  prompt: &str,
  image: Option<&str>,
  tried: &mut Vec<String>,
  last_err: &mut String,
) -> Option<(String, String)> {
  let start = std::time::Instant::now();
  let in_time = || start.elapsed().as_secs() < 75;

  if !keys.gemini_key.is_empty() {
    for (model, label) in [
      ("gemini-3.8-flash", "Gemini 3.8 Flash"),
      ("gemini-3.6-flash", "Gemini 3.6 Flash"),
      ("gemini-3.5-flash-lite", "Gemini 3.5 Flash-Lite"),
    ] {
      if !in_time() { break; }
      if is_paused(label) { continue; }
      tried.push(label.into());
      match call_gemini_chat(&keys.gemini_key, model, sys_prompt, history, prompt, image) {
        Ok(answer) => return Some((label.into(), answer)),
        Err(e) => *last_err = model_failed(label, &e),
      }
    }
  }

  if image.is_none() && !keys.groq_key.is_empty() {
    for (model, label) in [
      ("openai/gpt-oss-120b", "Groq GPT-OSS 120B"),
      ("openai/gpt-oss-20b", "Groq GPT-OSS 20B"),
      ("qwen/qwen3.8-27b", "Groq Qwen 3.8 27B"),
    ] {
      if !in_time() { break; }
      if is_paused(label) { continue; }
      tried.push(label.into());
      match call_openai_compat_chat(
        "https://api.groq.com/openai/v1/chat/completions",
        model, sys_prompt, history, prompt, Some(&keys.groq_key), &[], 20, None,
      ) {
        Ok(answer) => return Some((label.into(), answer)),
        Err(e) => *last_err = model_failed(label, &e),
      }
    }
  }

  if !keys.openrouter_key.is_empty() {
    let extra = [
      ("HTTP-Referer", "https://github.com/NOT-HashCloud/ZM-CORE"),
      ("X-Title", "ZM Core Guide AI"),
    ];
    for (model, label) in [
      ("openrouter/free", "OpenRouter Auto Free"),
      ("google/gemma-4-26b-a4b-it:free", "OpenRouter Gemma 4 Free"),
    ] {
      if !in_time() { break; }
      if is_paused(label) { continue; }
      tried.push(label.into());
      match call_openai_compat_chat(
        "https://openrouter.ai/api/v1/chat/completions",
        model, sys_prompt, history, prompt, Some(&keys.openrouter_key), &extra, 24, image,
      ) {
        Ok(answer) => return Some((label.into(), answer)),
        Err(e) => *last_err = model_failed(label, &e),
      }
    }
  }

  if image.is_some() {
    return None;
  }
  let local = try_local_ollama_chat(sys_prompt, history, prompt)?;
  tried.push(local.0.clone());
  Some(local)
}

// ======================= TAURI COMMANDS =======================

#[tauri::command]
pub async fn get_guide_ai_key_status(window: Window) -> Result<GuideAiKeyStatus, String> {
  assert_main_window(&window)?;
  tauri::async_runtime::spawn_blocking(|| {
    let vault = load_effective_vault();
    status_from_vault(&vault)
  })
  .await
  .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_guide_ai_keys(
  window: Window,
  keys: GuideAiKeys,
  clear_all: bool,
) -> Result<GuideAiKeyStatus, String> {
  assert_main_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || -> Result<GuideAiKeyStatus, String> {
    let _guard = match VAULT_LOCK.lock() {
      Ok(g) => g,
      Err(p) => p.into_inner(),
    };
    let mut vault = read_vault_unlocked();
    sync_zmk_into_dpapi_unlocked(&mut vault);

    if clear_all {
      vault.user = GuideAiKeys::default();
    } else {
      let clean = sanitize_keys_struct(&keys);
      if !clean.gemini_key.is_empty() {
        vault.user.gemini_key = clean.gemini_key;
      }
      if !clean.groq_key.is_empty() {
        vault.user.groq_key = clean.groq_key;
      }
      if !clean.openrouter_key.is_empty() {
        vault.user.openrouter_key = clean.openrouter_key;
      }
    }

    write_vault_unlocked(&vault)?;
    if let Ok(mut list) = PAUSED_MODELS.lock() {
      list.clear();
    }
    Ok(status_from_vault(&vault))
  })
  .await
  .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn load_guide_ai_workspace(window: Window) -> Result<GuideWorkspacePayload, String> {
  assert_trusted_window(&window)?;
  tauri::async_runtime::spawn_blocking(|| {
    let vault = load_effective_vault();
    let key_status = status_from_vault(&vault);
    let detected_rig = detect_local_rig_summary().to_string();

    let _cg = match CHATS_LOCK.lock() {
      Ok(g) => g,
      Err(p) => p.into_inner(),
    };
    let disk = load_chats_disk_unlocked();

    let preloaded_games: Vec<PreloadedGameMeta> = PRELOADED_GAMES_DB
      .iter()
      .map(|g| PreloadedGameMeta {
        title: g.title.to_string(),
        genre: g.genre.to_string(),
      })
      .collect();

    GuideWorkspacePayload {
      profile: disk.profile,
      detected_rig,
      threads: disk.threads,
      preloaded_games,
      key_status,
      wrong_count: read_wrong_answers().len(),
    }
  })
  .await
  .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_guide_player_memory(
  window: Window,
  player_name: String,
  rig_summary: String,
  playstyle_note: String,
  game_name: String,
  game_note: String,
  game_progress: Option<String>,
) -> Result<GuidePlayerProfile, String> {
  assert_trusted_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || -> Result<GuidePlayerProfile, String> {
    let _cg = match CHATS_LOCK.lock() {
      Ok(g) => g,
      Err(p) => p.into_inner(),
    };
    let mut disk = load_chats_disk_unlocked();
    let clean_name: String = player_name.trim().chars().take(40).collect();
    if !clean_name.is_empty() {
      disk.profile.player_name = clean_name;
    }
    let clean_rig: String = rig_summary.trim().chars().take(240).collect();
    disk.profile.rig_summary = if clean_rig.is_empty() {
      detect_local_rig_summary().to_string()
    } else {
      clean_rig
    };
    disk.profile.playstyle_note = playstyle_note.trim().chars().take(320).collect();

    let clean_game: String = game_name.trim().chars().take(MAX_GAME_CHARS).collect();
    if !clean_game.is_empty() {
      let canonical = find_preloaded_entry(&clean_game)
        .map(|e| e.title.to_string())
        .unwrap_or(clean_game);
      let note_trimmed: String = game_note.trim().chars().take(450).collect();
      if let Some(progress) = game_progress {
        let progress: String = progress.trim().chars().take(160).collect();
        if progress.is_empty() {
          disk.profile.game_progress.remove(&canonical);
        } else {
          disk.profile.game_progress.insert(canonical.clone(), progress);
        }
      }
      if note_trimmed.is_empty() {
        disk.profile.game_notes.remove(&canonical);
      } else {
        disk.profile.game_notes.insert(canonical, note_trimmed);
      }
    }

    save_chats_disk_unlocked(&mut disk)?;
    Ok(disk.profile)
  })
  .await
  .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn delete_guide_ai_thread(window: Window, thread_id: String) -> Result<Vec<GuideChatThread>, String> {
  assert_trusted_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || -> Result<Vec<GuideChatThread>, String> {
    let _cg = match CHATS_LOCK.lock() {
      Ok(g) => g,
      Err(p) => p.into_inner(),
    };
    let mut disk = load_chats_disk_unlocked();
    disk.threads.retain(|t| t.id != thread_id.trim());
    save_chats_disk_unlocked(&mut disk)?;
    Ok(disk.threads)
  })
  .await
  .map_err(|e| e.to_string())?
}

// FIX #300: removes only the latest question/answer turn when last_turn_only is true,
// so clicking Undo Turn never wipes earlier turns in the saved chat.
pub(crate) fn trim_guide_thread_messages(messages: &mut Vec<GuideChatMessage>, last_turn_only: bool) {
  if !last_turn_only {
    messages.clear();
    return;
  }
  while messages.last().map(|m| m.role != "user").unwrap_or(false) {
    messages.pop();
  }
  if messages.last().map(|m| m.role == "user").unwrap_or(false) {
    messages.pop();
  }
}

#[tauri::command]
pub async fn clear_guide_ai_thread(
  window: Window,
  thread_id: String,
  last_turn_only: Option<bool>,
) -> Result<Option<GuideChatThread>, String> {
  assert_trusted_window(&window)?;
  let only_last = last_turn_only.unwrap_or(false);
  tauri::async_runtime::spawn_blocking(move || -> Result<Option<GuideChatThread>, String> {
    let _cg = match CHATS_LOCK.lock() {
      Ok(g) => g,
      Err(p) => p.into_inner(),
    };
    let mut disk = load_chats_disk_unlocked();
    let mut updated = None;
    for t in &mut disk.threads {
      if t.id == thread_id.trim() {
        trim_guide_thread_messages(&mut t.messages, only_last);
        t.updated_sec = now_sec();
        updated = Some(t.clone());
        break;
      }
    }
    save_chats_disk_unlocked(&mut disk)?;
    Ok(updated)
  })
  .await
  .map_err(|e| e.to_string())?
}

// FIX #251: marks or unmarks one answer, and keeps the list of wrong answers up to date.
#[tauri::command]
pub async fn mark_guide_answer_wrong(
  window: Window,
  thread_id: String,
  ts_sec: u64,
  wrong: bool,
) -> Result<WrongAnswerReply, String> {
  assert_main_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || -> Result<WrongAnswerReply, String> {
    let _cg = match CHATS_LOCK.lock() {
      Ok(g) => g,
      Err(p) => p.into_inner(),
    };
    let mut disk = load_chats_disk_unlocked();
    let thread = disk.threads.iter_mut().find(|t| t.id == thread_id).ok_or("This chat was not found.")?;
    let at = thread
      .messages
      .iter()
      .position(|m| m.role == "bot" && m.ts_sec == ts_sec)
      .ok_or("This answer was not found.")?;
    thread.messages[at].wrong = wrong;
    let answer = thread.messages[at].clone();
    let question = thread.messages[..at]
      .iter()
      .rev()
      .find(|m| m.role == "user")
      .map(|m| m.text.clone())
      .unwrap_or_default();
    let changed = thread.clone();

    let mut list = read_wrong_answers();
    list.retain(|w| w.answer != answer.text);
    if wrong {
      list.push(WrongAnswer { ts_sec, game: changed.game.clone(), question, answer: answer.text, meta: answer.meta });
    }
    let extra = list.len().saturating_sub(200);
    list.drain(0..extra);
    write_json_atomic(&wrong_answers_path(), &list)?;
    save_chats_disk_unlocked(&mut disk)?;
    Ok(WrongAnswerReply { thread: changed, count: list.len() })
  })
  .await
  .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn export_wrong_answers(app: AppHandle, window: Window) -> Result<String, String> {
  assert_main_window(&window)?;
  let owner = crate::vault_io::owner_hwnd_val(&app);
  tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
    let list = read_wrong_answers();
    if list.is_empty() {
      return Err("No answer is marked as wrong.".into());
    }
    let filter = crate::vault_io::make_filter_wide(&[("Text file (*.txt)", "*.txt")]);
    let dest = crate::vault_io::run_file_dialog_blocking(
      owner, true, "Save Wrong Answers", "ZM_Core_Wrong_Answers.txt", "txt", filter,
    );
    if dest.is_empty() {
      return Ok(dest);
    }
    let text: String = list
      .iter()
      .enumerate()
      .map(|(i, w)| {
        format!(
          "=== {} | {} ===\r\nQUESTION: {}\r\nANSWER: {}\r\nMODEL AND SOURCES: {}\r\n\r\n",
          i + 1, w.game, w.question, w.answer.replace('\n', "\r\n"), w.meta
        )
      })
      .collect();
    std::fs::write(&dest, text).map_err(|e| e.to_string())?;
    Ok(dest)
  })
  .await
  .map_err(|e| e.to_string())?
}

// FIX #292: imports a text file about the player. With remove, the imported file is deleted again.
#[tauri::command]
pub async fn import_guide_notes(app: AppHandle, window: Window, remove: bool) -> Result<GuidePlayerProfile, String> {
  assert_main_window(&window)?;
  let owner = crate::vault_io::owner_hwnd_val(&app);
  tauri::async_runtime::spawn_blocking(move || -> Result<GuidePlayerProfile, String> {
    let mut imported = (String::new(), 0usize);
    let mut picked = String::new();
    if !remove {
      let filter = crate::vault_io::make_filter_wide(&[("Text files (*.txt;*.md)", "*.txt;*.md")]);
      picked = crate::vault_io::run_file_dialog_blocking(owner, false, "Import a Text File for Guide AI", "", "txt", filter);
      if !picked.is_empty() {
        let size = std::fs::metadata(&picked).map_err(|e| e.to_string())?.len();
        if size > MAX_NOTES_BYTES {
          return Err("The file must be smaller than 2 MB.".into());
        }
        let text = decode_text_file(&std::fs::read(&picked).map_err(|e| e.to_string())?)?;
        std::fs::write(notes_path(), &text).map_err(|e| e.to_string())?;
        let name = Path::new(&picked).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        imported = (name, text.chars().count());
      }
    }
    let _cg = match CHATS_LOCK.lock() {
      Ok(g) => g,
      Err(p) => p.into_inner(),
    };
    let mut disk = load_chats_disk_unlocked();
    if remove {
      let _ = std::fs::remove_file(notes_path());
    }
    if remove || !picked.is_empty() {
      disk.profile.notes_name = imported.0;
      disk.profile.notes_chars = imported.1;
      save_chats_disk_unlocked(&mut disk)?;
    }
    Ok(disk.profile)
  })
  .await
  .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn ask_guide_ai(
  window: Window,
  thread_id: Option<String>,
  game_name: String,
  question: String,
  allow_spoilers: bool,
  library_games: Option<Vec<String>>,
  keys: Option<GuideAiKeys>,
  image: Option<String>,
) -> Result<GuideAiReply, String> {
  assert_trusted_window(&window)?;
  let raw_g: String = game_name.trim().chars().take(MAX_GAME_CHARS).collect();
  let q: String = question.trim().chars().take(MAX_QUESTION_CHARS).collect();
  if q.is_empty() {
    return Ok(GuideAiReply {
      ok: false,
      answer: String::new(),
      provider: String::new(),
      tried: Vec::new(),
      error: "Type a question first.".into(),
      thread_id: thread_id.unwrap_or_default(),
      detected_game: raw_g,
      sources_used: Vec::new(),
      thread: None,
    });
  }

  let lib_list: Vec<String> = library_games
    .unwrap_or_default()
    .into_iter()
    .map(|s| s.trim().chars().take(90).collect::<String>())
    .filter(|s| !s.is_empty())
    .take(80)
    .collect();
  let transient = keys.unwrap_or_default();
  let req_tid = thread_id.unwrap_or_default().trim().to_string();
  let image = match image {
    Some(raw) if !raw.is_empty() => Some(clean_picture(&raw)?),
    _ => None,
  };

  tauri::async_runtime::spawn_blocking(move || -> GuideAiReply {
    // 1. Load player memory & active thread history
    let (profile_snap, existing_thread_opt, other_threads) = {
      let _cg = match CHATS_LOCK.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
      };
      let disk = load_chats_disk_unlocked();
      let found = if !req_tid.is_empty() && req_tid != "new" {
        disk.threads.iter().find(|t| t.id == req_tid).cloned()
      } else {
        None
      };
      let others: Vec<GuideChatThread> = disk.threads.iter().filter(|t| t.id != req_tid).cloned().collect();
      (disk.profile, found, others)
    };

    let thread_game_fallback = existing_thread_opt
      .as_ref()
      .map(|t| t.game.as_str())
      .unwrap_or("");
    let effective_game_input = if !raw_g.is_empty() { raw_g.as_str() } else { thread_game_fallback };

    // 2. Identify game & pull 3-Layer RAG context
    let (detected_game, preloaded) = identify_game_from_inputs(effective_game_input, &q, &lib_list);
    let search_q = build_search_question(
      &q,
      existing_thread_opt.as_ref().map(|t| t.messages.as_slice()).unwrap_or(&[]),
    );
    let search_q = match profile_snap.game_progress.get(&detected_game) {
      Some(progress) if asks_what_is_next(&q) => format!("{} next main quest chapter list in order", progress),
      _ => search_q,
    };
    let (rag_block, mut sources_used) = gather_grounded_rag_context(&detected_game, preloaded, &search_q);

    // 3. Build personalized player & progress memory block
    let mut mem_lines: Vec<String> = Vec::new();
    if !profile_snap.player_name.is_empty() {
      mem_lines.push(format!("Player Name: {}", profile_snap.player_name));
    }
    if !profile_snap.rig_summary.is_empty() {
      mem_lines.push(format!("Player PC Specs: {}", profile_snap.rig_summary));
    }
    if !profile_snap.playstyle_note.is_empty() {
      mem_lines.push(format!("Player Preferences: {}", profile_snap.playstyle_note));
    }
    if !detected_game.is_empty() {
      if let Some(gnote) = profile_snap.game_notes.get(&detected_game) {
        if !gnote.trim().is_empty() {
          mem_lines.push(format!("Player's Saved Progress/Build in {}: {}", detected_game, gnote.trim()));
          if !sources_used.iter().any(|s| s == "Player Memory") {
            sources_used.insert(0, "Player Memory".into());
          }
        }
      }
      let past: Vec<String> = other_threads
        .iter()
        .filter(|t| t.game == detected_game)
        .flat_map(|t| t.messages.iter().rev().filter(|m| m.role == "user").take(2))
        .take(6)
        .map(|m| m.text.chars().take(140).collect::<String>())
        .collect();
      if !past.is_empty() {
        mem_lines.push(format!(
          "Earlier questions this player asked about {} in other chats: {}",
          detected_game,
          past.join(" | ")
        ));
      }
      let pt = lookup_logged_playtime_summary(&detected_game);
      if !pt.is_empty() {
        mem_lines.push(pt);
      }
    }
    if !lib_list.is_empty() {
      let sample: Vec<&str> = lib_list.iter().take(12).map(|s| s.as_str()).collect();
      mem_lines.push(format!("Games in Player's ZM Core Library: {}", sample.join(", ")));
    }

    let notes_file = std::fs::read_to_string(notes_path()).unwrap_or_default();
    let notes = pick_notes(&notes_file, &format!("{} {}", search_q, detected_game));
    if !notes.is_empty() {
      mem_lines.push(format!("Player's own notes, imported from a file:\n{}", notes));
      sources_used.push("Your Notes".into());
    }
    if !detected_game.is_empty() {
      for bad in read_wrong_answers().iter().rev().filter(|w| w.game == detected_game).take(2) {
        mem_lines.push(format!(
          "The player marked this earlier answer as WRONG, so do not repeat it. Question: {} Answer: {}",
          bad.question.chars().take(160).collect::<String>(),
          bad.answer.chars().take(300).collect::<String>()
        ));
      }
    }

    let spoiler_rule = if allow_spoilers {
      "SPOILER POLICY: Spoilers are ALLOWED by the user. Give exact boss names, plot details, item locations, and full solutions."
    } else {
      "SPOILER POLICY: STRICTLY SPOILER-FREE. Answer ONLY the exact step, fix, or build question asked. NEVER reveal future bosses, story twists, endings, character deaths, or late-game surprises that the player has not mentioned yet. If asked what is in an area, name only the next required boss and offer to list the rest."
    };

    let progress = profile_snap.game_progress.get(&detected_game);
    let spoiler_rule = format!("{}{}", spoiler_rule, progress_rule(progress, allow_spoilers));

    let sys_prompt = format!(
      "You are ZM Core Guide AI v2, an expert, zero-fluff PC gaming & troubleshooting assistant.\n\
       {}\n\
       ACCURACY RULES:\n\
       1. Ground your answer strictly in the VERIFIED GAME PROFILE, PCGAMINGWIKI DATA, and LIVE GUIDE SNIPPETS provided when relevant. Never invent fake menu names, fake config paths, or nonexistent items. If the reference data is about a different game or does not answer the question, ignore it and say what you are unsure about. Use the correct names of items, skills, bosses and places, and never invent one. If you do not know a name, describe the thing in a few words and do not mention that the name is missing. Never guess the order of chapters, quests or bosses, their numbers, or their objectives. If the reference data does not contain them, say plainly that you could not find them. Do not recommend gear the player cannot have yet.\n\
       2. For crashes, FPS drops, stutter, saves, or controller bugs: tailor instructions specifically to the player's Windows 11 PC specs (e.g. NVIDIA Control Panel, exact %APPDATA%/%LOCALAPPDATA% paths, DX11/DX12 flags) using clear numbered steps.\n\
       3. Keep answers Scannable, Direct, and Practical while playing (short bullet points, bold key items/paths). If something varies by game patch and isn't confirmed in the reference data, say so briefly instead of guessing.\n\n\
       [PLAYER & HARDWARE MEMORY]\n{}",
      spoiler_rule,
      mem_lines.join("\n")
    );

    let game_header = if detected_game.is_empty() {
      "General PC Gaming".to_string()
    } else {
      detected_game.clone()
    };

    let final_user_prompt = if rag_block.is_empty() {
      format!("Active Game: {}\nQuestion: {}", game_header, q)
    } else {
      format!(
        "Active Game: {}\n\n{}\n\nPlayer Question: {}",
        game_header, rag_block, q
      )
    };

    let prior_history: Vec<GuideChatMessage> = existing_thread_opt
      .as_ref()
      .map(|t| t.messages.iter().filter(|m| !m.wrong).cloned().collect())
      .unwrap_or_default();

    // 4. Execute Omni-Route Multi-Turn Waterfall
    let vault = load_effective_vault();
    let gem_key = pick_key(&transient.gemini_key, &vault.user.gemini_key, &vault.bundled.gemini_key);
    let groq_key = pick_key(&transient.groq_key, &vault.user.groq_key, &vault.bundled.groq_key);
    let or_key = pick_key(&transient.openrouter_key, &vault.user.openrouter_key, &vault.bundled.openrouter_key);
    let has_any_key = !gem_key.is_empty() || !groq_key.is_empty() || !or_key.is_empty();

    let route_keys = GuideAiKeys { gemini_key: gem_key, groq_key, openrouter_key: or_key };
    let mut tried: Vec<String> = Vec::new();
    let mut last_err = String::new();
    let winning_ans = ask_best_model(
      &route_keys, &sys_prompt, &prior_history, &final_user_prompt, image.as_deref(), &mut tried, &mut last_err,
    );
    let Some((provider, mut answer)) = winning_ans else {
      let can_see = !route_keys.gemini_key.is_empty() || !route_keys.openrouter_key.is_empty();
      let err_msg = if image.is_some() && !can_see {
        "Screenshots need a free Gemini or OpenRouter key. Add one under API Keys.".to_string()
      } else if !has_any_key {
        "Click 'API Keys' above and paste 1-3 free keys (Google AI Studio Gemini, Groq, or OpenRouter -- free with no credit card).".to_string()
      } else {
        format!(
          "All configured AI routes failed or hit quota ({}). Add a second free key in 'API Keys' so Omni-Route can auto-failover.",
          last_err
        )
      };
      return GuideAiReply {
        ok: false,
        answer: String::new(),
        provider: String::new(),
        tried,
        error: err_msg,
        thread_id: req_tid,
        detected_game,
        sources_used,
        thread: existing_thread_opt,
      };
    };

    // FIX #250/#293: names that are in none of the sources are looked up in the wiki. Only the ones
    // that are missing there too go back to the model, once.
    let mut names_tag = String::new();
    if image.is_none() && !rag_block.is_empty() && !detected_game.is_empty() {
      let asked_before: Vec<&str> = prior_history.iter().filter(|m| m.role == "user").map(|m| m.text.as_str()).collect();
      let known = format!("{}\n{}\n{}\n{}", rag_block, sys_prompt, q, asked_before.join("\n"));
      let unknown = unconfirmed_names(&answer, &known);
      let missing = if unknown.is_empty() { Some(unknown) } else { names_missing_in_wiki(&detected_game, &unknown) };
      match missing {
        None => names_tag = " \u{b7} Names not checked".into(),
        Some(list) if list.is_empty() => names_tag = " \u{b7} Names Checked".into(),
        Some(list) => {
          let fix_prompt = format!(
            "This answer was written for a player of {}. These names were not found in the game's wiki: {}.\n\
             Rewrite the answer. If a name is an item, skill, boss, character or place, describe it in general words instead. \
             If it is a heading, a menu name or ordinary words, keep it. Never write that a name is missing or not confirmed. \
             Change nothing else. Keep the language and the format. Return only the answer.\n\nANSWER:\n{}",
            detected_game,
            list.join("; "),
            answer
          );
          let (mut fix_tried, mut fix_err) = (Vec::new(), String::new());
          let fixed = ask_best_model(
            &route_keys, "You correct answers of a game guide.", &[], &fix_prompt, None, &mut fix_tried, &mut fix_err,
          );
          match fixed {
            Some((_, text)) if text.chars().count() * 3 >= answer.chars().count() => {
              answer = text;
              let gone: Vec<&str> = list.iter().map(|n| n.as_str()).filter(|n| !answer.contains(n)).collect();
              names_tag = " \u{b7} Names Checked".into();
              if !gone.is_empty() {
                names_tag.push_str(&format!(", removed: {}", gone.join(", ")));
              }
            }
            _ => names_tag = format!(" \u{b7} Not confirmed: {}", list.join(", ")),
          }
        }
      }
    }
    // 5. Persist user turn + grounded AI reply into guide_chats.json
    let ts = now_sec();
    let user_meta = format!(
      "{}{}",
      if detected_game.is_empty() { String::new() } else { format!("{} · ", detected_game) },
      if allow_spoilers { "Spoilers Allowed" } else { "Spoiler-Free" }
    );
    let user_meta = if image.is_some() { format!("{} \u{b7} Screenshot", user_meta) } else { user_meta };
    let src_badge = if sources_used.is_empty() {
      String::new()
    } else {
      format!(" · Grounded: {}", sources_used.join(" + "))
    };
    let bot_meta = format!(
      "{}{} · {}",
      provider,
      src_badge,
      if allow_spoilers { "Spoilers Allowed" } else { "Spoiler-Free" }
    );

    let bot_meta = format!("{}{}", bot_meta, names_tag);
    // Show why a better model was skipped instead of hiding it.
    let bot_meta = if last_err.is_empty() {
      bot_meta
    } else {
      format!("{} | Skipped {}", bot_meta, last_err.chars().take(110).collect::<String>())
    };

    let saved_thread = {
      let _cg = match CHATS_LOCK.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
      };
      let mut disk = load_chats_disk_unlocked();

      let idx_opt = if !req_tid.is_empty() && req_tid != "new" {
        disk.threads.iter().position(|t| t.id == req_tid)
      } else {
        None
      };

      let short_q: String = q.chars().take(44).collect();
      let auto_title = if detected_game.is_empty() {
        short_q
      } else {
        format!("{}: {}", detected_game, short_q)
      };

      let turns = vec![
        GuideChatMessage { role: "user".into(), text: q, meta: user_meta, ts_sec: ts, wrong: false },
        GuideChatMessage { role: "bot".into(), text: answer.clone(), meta: bot_meta, ts_sec: ts, wrong: false },
      ];
      let out_thread = if let Some(idx) = idx_opt {
        let t = &mut disk.threads[idx];
        if !detected_game.is_empty() {
          t.game = detected_game.clone();
        }
        if t.messages.is_empty() || t.title == "New Chat" {
          t.title = auto_title;
        }
        t.updated_sec = ts;
        t.messages.extend(turns);
        t.clone()
      } else {
        let new_id = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(1);
        let fresh = GuideChatThread {
          id: format!("gt_{}", new_id),
          title: auto_title,
          game: detected_game.clone(),
          updated_sec: ts,
          messages: turns,
        };
        disk.threads.insert(0, fresh.clone());
        fresh
      };
      let _ = save_chats_disk_unlocked(&mut disk);
      out_thread
    };

    GuideAiReply {
      ok: true,
      answer,
      provider,
      tried,
      error: String::new(),
      thread_id: saved_thread.id.clone(),
      detected_game,
      sources_used,
      thread: Some(saved_thread),
    }
  })
  .await
  .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn only_invented_names_are_reported() {
    let known = "The boss drops Rivers of Blood near the lake.";
    let answer = "Use **Rivers of Blood** first. Then look for the Moonlit Golden Sword, and open NVIDIA Control Panel.";
    assert_eq!(unconfirmed_names(answer, known), vec!["Moonlit Golden Sword"]);
    assert!(unconfirmed_names("Equip Rivers of Blood now.", known).is_empty());
  }

  #[test]
  fn long_notes_are_cut_to_the_parts_that_fit() {
    let filler = "Nothing special happened in this part of the diary today.\n".repeat(200);
    let text = format!("I play with a controller.\n\n{}\nMy Bloodhound build uses dexterity.\n", filler);
    let picked = pick_notes(&text, "Which stat for my bloodhound build?");
    assert!(picked.contains("controller") && picked.contains("Bloodhound"));
    assert!(picked.chars().count() < 4000);
    assert_eq!(pick_notes("Short file.", "anything"), "Short file.");
  }

  #[test]
  fn wiki_parts_fit_the_question() {
    let story = "Malenia story text ".repeat(100);
    let help = "To dodge her attacks use this strategy in phase two ".repeat(11);
    let words = vec!["malenia".to_string()];
    let picked = wiki_passages(&format!("<p>{}</p><p>{}</p>", story, help), &words, wiki_intent("How do I beat Malenia?"));
    assert!(picked.contains("strategy"));
    assert!(wiki_intent("hello").is_empty());
    assert!(known_wiki_api("Ghost of Tsushima").is_some());
  }

  #[test]
  fn headings_are_not_item_names() {
    let answer = "* **Stagger Lock:** Hit her often.\n### The Heavy Advantage\n1. **Avoid Slow Spells/AoWs:** They take long.";
    assert!(unconfirmed_names(answer, "nothing").is_empty());
    assert_eq!(unconfirmed_names("* **Moonlit Golden Sword:** Drops in a cave.", "nothing"), vec!["Moonlit Golden Sword"]);
    assert_eq!(unconfirmed_names("Punish Recovery: use the Moonlit Golden Sword.", "nothing"), vec!["Moonlit Golden Sword"]);
  }

  #[test]
  fn questions_about_what_is_next_use_the_progress() {
    assert!(asks_what_is_next("what is the next chapter"));
    assert!(!asks_what_is_next("How do I beat Malenia?"));
    let search = "finished The Word of Fate next main quest chapter list in order";
    assert_eq!(wiki_search_words(search, "God of War"), vec!["word", "fate"]);
    let page = "<p>Quest</p><aside>Previous Into the Fire Next Forging Destiny</aside>";
    let words = vec!["fate".to_string()];
    assert!(wiki_passages(page, &words, wiki_intent(search)).contains("Forging Destiny"));
    let answer = "* Dodge the Ground Slam \u{2013} Red rings show the timing.\n* Leave Midgard - Talk to her.";
    assert!(unconfirmed_names(answer, "nothing").is_empty());
  }

  #[test]
  fn busy_models_are_paused() {
    let note = model_failed("OpenRouter Auto Free", "This model is currently experiencing high demand.");
    assert!(note.contains("too busy") && is_paused("OpenRouter Auto Free"));
  }

  #[test]
  fn verbs_are_not_part_of_a_name() {
    assert_eq!(without_verb("Surviving Waterfowl Dance"), "Waterfowl Dance");
    assert_eq!(without_verb("Moonlit Golden Sword"), "Moonlit Golden Sword");
  }

  #[test]
  fn slow_models_are_paused_but_never_the_last_one() {
    assert!(model_failed("Gemini 3.8 Flash", "curl: (28) Operation timed out").contains("too slow"));
    model_failed("Gemini 3.5 Flash-Lite", "curl: (28) Operation timed out");
    model_failed("Groq GPT-OSS 20B", "Invalid key");
    assert!(is_paused("Gemini 3.8 Flash"));
    assert!(!is_paused("Gemini 3.5 Flash-Lite"));
    assert!(!is_paused("Groq GPT-OSS 20B"));
  }

  #[test]
  fn text_files_are_decoded() {
    assert_eq!(decode_text_file(b"\xEF\xBB\xBFhello").unwrap(), "hello");
    assert_eq!(decode_text_file(&[0xFF, 0xFE, b'h', 0, b'i', 0]).unwrap(), "hi");
    assert!(decode_text_file(b"  ").is_err());
    assert!(decode_text_file(&[0xC7, 0xE1, 0x20]).is_err());
  }

  #[test]
  fn the_wiki_search_uses_the_important_words() {
    assert_eq!(wiki_search_words("How do I beat Malenia in Elden Ring?", "Elden Ring"), vec!["malenia"]);
    assert!(wiki_candidates("Black Myth: Wukong").iter().any(|c| c.0 == "https://blackmythwukong.fandom.com/api.php"));
    assert_eq!(wiki_candidates("Dark Souls III").len(), 1);
  }

  #[test]
  fn old_profiles_and_bad_pictures_are_handled() {
    let old: GuidePlayerProfile = serde_json::from_str(r#"{"player_name":"A","game_notes":{"X":"y"}}"#).unwrap();
    assert!(old.game_progress.is_empty() && old.game_notes.len() == 1);
    assert!(clean_picture("data:image/jpeg;base64,AAAA").is_ok());
    assert!(clean_picture("file:///C:/x.jpg").is_err());
    assert!(progress_rule(None, false).is_empty());
  }

  #[test]
  fn undo_turn_keeps_earlier_messages() {
    let msg = |role: &str, text: &str| GuideChatMessage {
      role: role.into(), text: text.into(), ..Default::default()
    };
    let mut msgs = vec![msg("user", "q1"), msg("bot", "a1"), msg("user", "q2"), msg("bot", "a2")];
    trim_guide_thread_messages(&mut msgs, true);
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0].text, "q1");
    assert_eq!(msgs[1].text, "a1");
    trim_guide_thread_messages(&mut msgs, false);
    assert!(msgs.is_empty());
  }

  #[test]
  fn rate_limited_and_missing_models_are_paused_for_10m() {
    let q = model_failed("Gemini 3.6 Flash", "You exceeded your current quota, please check your plan.");
    assert!(q.contains("free limit") && is_paused("Gemini 3.6 Flash"));
    let m = model_failed("Groq GPT-OSS 120B", "models/gpt-oss-120b is not found for API version v1");
    assert!(m.contains("unavailable") && is_paused("Groq GPT-OSS 120B"));
    let auth = model_failed("OpenRouter Auto Free AuthTest", "API key not valid. Please pass a valid API key.");
    assert!(auth.contains("API key not valid") && !is_paused("OpenRouter Auto Free AuthTest"));
  }
}
