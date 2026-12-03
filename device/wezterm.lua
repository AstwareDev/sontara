-- WezTerm set up to open straight into Sontara.
--
-- You don't need to copy this file anywhere by hand: run `sontara setup`
-- once (or double-click sontara.exe on Windows) and it writes a copy next
-- to Sontara's settings, with the two lines below filled in, and puts a
-- Sontara icon on the desktop and in the Start menu / app list. That icon
-- opens WezTerm with this file, fullscreen, already running Sontara.
--
-- On the Sontara device, `sontara setup --kiosk` does the same and also
-- starts Sontara when the device logs in.
--
-- What it does: one fullscreen window running Sontara, no tab bar or title
-- bar, amber on charcoal, Kitty graphics on so charts are real pictures.
-- F11 leaves or returns to fullscreen.

local wezterm = require 'wezterm'
local act = wezterm.action
local config = wezterm.config_builder()

local windows = wezterm.target_triple:find('windows') ~= nil

-- Filled in by `sontara setup`. Left empty, Sontara is looked for in the
-- usual place.
local SONTARA = nil
-- Kiosk: Sontara starts again if it quits, so the screen is never left on
-- an empty shell (the device). Otherwise quitting Sontara closes the window.
local KIOSK = true

if SONTARA == nil then
  SONTARA = windows and 'sontara.exe' or '/usr/local/bin/sontara'
end

if KIOSK and not windows then
  config.default_prog = { '/bin/sh', '-c', 'while true; do "' .. SONTARA .. '"; sleep 1; done' }
else
  config.default_prog = { SONTARA }
end
config.exit_behavior = 'Close'

config.set_environment_variables = {
  -- Pictures through the Kitty protocol (turned on below).
  SONTARA_GRAPHICS = 'kitty',
  -- `tab news` inside Sontara opens a pane beside it, since there is no
  -- tab bar to show new tabs.
  SONTARA_WEZTERM_SPLIT = '1',
}
config.enable_kitty_graphics = true

-- Smooth motion: Sontara animates price flashes and chart sweeps, so let
-- WezTerm draw up to 60 frames a second.
config.max_fps = 60
config.animation_fps = 60

-- Kiosk look: fullscreen, nothing around the terminal.
config.enable_tab_bar = false
config.window_decorations = 'RESIZE'
config.window_padding = { left = 6, right = 6, top = 4, bottom = 2 }
config.window_close_confirmation = 'NeverPrompt'
config.audible_bell = 'Disabled'
config.check_for_updates = false
config.hide_mouse_cursor_when_typing = true
config.adjust_window_size_when_changing_font_size = false
config.default_cursor_style = 'SteadyBar'
-- Windows that open with the title "Sontara", whatever runs inside.
wezterm.on('format-window-title', function()
  return 'Sontara'
end)

wezterm.on('gui-startup', function(cmd)
  local _, _, window = wezterm.mux.spawn_window(cmd or {})
  window:gui_window():toggle_fullscreen()
end)

-- The dense three-column layout wants about 160x40 cells. 12pt fills a
-- 1920x1080 panel with room to spare; Ctrl+= and Ctrl+- adjust it.
-- JetBrains Mono comes built into WezTerm, so it is always there.
config.font = wezterm.font_with_fallback { 'JetBrains Mono', 'DejaVu Sans Mono' }
config.font_size = 12.0
config.line_height = 1.0
config.freetype_load_target = 'Light'

-- Amber on charcoal. The background matches what Sontara assumes when it
-- has to paint a solid background behind a picture (Sixel). The palette's
-- cyan slots are amber, so nothing on screen is ever cyan.
local amber = '#ffaa00'
config.colors = {
  foreground = '#dadad4',
  background = '#141414',
  cursor_bg = amber,
  cursor_fg = '#141414',
  cursor_border = amber,
  selection_bg = '#4a3500',
  selection_fg = '#ffffff',
  split = '#3a2c0c',
  visual_bell = '#2a2000',
  ansi = { '#141414', '#ff5454', '#26d07c', amber, '#5ca6ff', '#c480ff', '#d9a441', '#dadad4' },
  brights = { '#767676', '#ff7a7a', '#5ee0a0', '#ffc44d', '#8cc0ff', '#d8a8ff', '#f0c060', '#ffffff' },
}
-- Panes that aren't focused dim slightly, so it's clear where keys go.
config.inactive_pane_hsb = { saturation = 0.9, brightness = 0.7 }

-- Only the keys Sontara needs. Sontara uses Tab, Ctrl+K, arrows and
-- letters itself, so none of these clash.
config.disable_default_key_bindings = true
config.keys = {
  { key = 'F11', action = act.ToggleFullScreen },
  { key = 'c', mods = 'CTRL|SHIFT', action = act.CopyTo 'Clipboard' },
  { key = 'v', mods = 'CTRL|SHIFT', action = act.PasteFrom 'Clipboard' },
  { key = '=', mods = 'CTRL', action = act.IncreaseFontSize },
  { key = '-', mods = 'CTRL', action = act.DecreaseFontSize },
  { key = '0', mods = 'CTRL', action = act.ResetFontSize },
  -- Panes opened with `tab`: move between them and close them.
  { key = 'LeftArrow', mods = 'CTRL|SHIFT', action = act.ActivatePaneDirection 'Left' },
  { key = 'RightArrow', mods = 'CTRL|SHIFT', action = act.ActivatePaneDirection 'Right' },
  { key = 'UpArrow', mods = 'CTRL|SHIFT', action = act.ActivatePaneDirection 'Up' },
  { key = 'DownArrow', mods = 'CTRL|SHIFT', action = act.ActivatePaneDirection 'Down' },
  { key = 'w', mods = 'CTRL|SHIFT', action = act.CloseCurrentPane { confirm = false } },
  { key = 'z', mods = 'CTRL|SHIFT', action = act.TogglePaneZoomState },
  -- A shell for maintenance, in a pane below.
  {
    key = 'Enter',
    mods = 'CTRL|SHIFT',
    action = act.SplitVertical { args = windows and { 'powershell.exe', '-NoLogo' } or { '/bin/bash', '-l' } },
  },
  { key = 'r', mods = 'CTRL|SHIFT', action = act.ReloadConfiguration },
}

return config
