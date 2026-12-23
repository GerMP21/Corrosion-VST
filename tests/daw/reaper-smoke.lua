-- The REAPER side of reaper-smoke.sh, which installs it as REAPER's startup
-- script. Builds a project with the CLAP plugin and one MIDI note, sets a
-- parameter, renders to WAV, saves, reopens and reads the parameter back.
-- Each step writes a line to result.txt; the shell script judges them.
local dir = os.getenv("CORROSION_SMOKE_DIR")
local result = io.open(dir .. "/result.txt", "w")
local function say(key, value)
  result:write(key, "=", tostring(value), "\n")
  result:flush()
end

-- The parameter that must survive the round trip, and its value (0..1).
local PARAMETER, VALUE = "Rust", 0.37

local function find_parameter(track)
  for i = 0, reaper.TrackFX_GetNumParams(track, 0) - 1 do
    local _, name = reaper.TrackFX_GetParamName(track, 0, i, "")
    if name == PARAMETER then return i end
  end
end

local function finish()
  say("done", "yes")
  result:close()
  reaper.Main_OnCommand(40004, 0) -- File: Quit REAPER
end

local function run()
  say("reaper", reaper.GetAppVersion())
  reaper.InsertTrackAtIndex(0, true)
  local track = reaper.GetTrack(0, 0)
  local fx = reaper.TrackFX_AddByName(track, "CLAP: Corrosion", false, -1)
  say("fx", fx)
  if fx < 0 then return finish() end
  local index = find_parameter(track)
  say("parameter", index)
  if not index then return finish() end
  say("before", reaper.TrackFX_GetParamNormalized(track, fx, index))
  reaper.TrackFX_SetParamNormalized(track, fx, index, VALUE)

  -- C3 at velocity 100 for one second, in a two-second item.
  local item = reaper.CreateNewMIDIItemInProj(track, 0, 2, false)
  local take = reaper.GetActiveTake(item)
  local note_off = reaper.MIDI_GetPPQPosFromProjTime(take, 1)
  reaper.MIDI_InsertNote(take, false, false, 0, note_off, 0, 48, 100, false)

  -- Render the whole project: master mix, 48 kHz stereo, 24-bit WAV.
  local function set(key, value) reaper.GetSetProjectInfo(0, key, value, true) end
  set("RENDER_SETTINGS", 0)
  set("RENDER_BOUNDSFLAG", 1)
  set("RENDER_SRATE", 48000)
  set("RENDER_CHANNELS", 2)
  set("RENDER_ADDTOPROJ", 0)
  reaper.GetSetProjectInfo_String(0, "RENDER_FILE", dir, true)
  reaper.GetSetProjectInfo_String(0, "RENDER_PATTERN", "render", true)
  reaper.GetSetProjectInfo_String(0, "RENDER_FORMAT", "ZXZhdxgAAA==", true)
  reaper.Main_OnCommand(42230, 0) -- render, last settings, close the dialog
  say("rendered", reaper.file_exists(dir .. "/render.wav"))

  local project = dir .. "/smoke.rpp"
  reaper.Main_SaveProjectEx(0, project, 0)
  say("saved", reaper.file_exists(project))
  -- "noprompt:" opens it without asking about the current project.
  reaper.Main_openProject("noprompt:" .. project)
  track = reaper.GetTrack(0, 0)
  say("reopened", track and reaper.TrackFX_GetCount(track) or 0)
  index = track and find_parameter(track)
  say("expected", VALUE)
  say("restored", index and reaper.TrackFX_GetParamNormalized(track, 0, index))
  finish()
end

-- Wait for REAPER's main window before touching the project.
reaper.defer(function()
  local ok, message = xpcall(run, debug.traceback)
  if not ok then
    say("error", (message:gsub("\n", " | ")))
    finish()
  end
end)
