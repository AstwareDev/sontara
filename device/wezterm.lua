-- WezTerm setup for the Sontara device.
--
-- One fullscreen window running Sontara: no tab bar, no title bar, no
-- padding, amber on charcoal, and Kitty graphics turned on so charts and
-- the supply map are drawn as real pictures.
--
-- Install: copy to ~/.config/wezterm/wezterm.lua for the user the device
-- logs in as, and start `wezterm` from the session (or the display
-- manager's autostart). Sontara is expected at /usr/local/bin/sontara.

local wezterm = require 'wezterm'
local act = wezterm.action
local config = wezterm.config_builder()

local SONTARA = '/usr/local/bin/sontara'

-- Sontara starts again if it quits or crashes, so the screen is never left
-- on an empty shell. For a developer shell, press Ctrl+Shift+Enter.
config.default_prog = { '/bin/sh', '-c', 'while true; do ' .. SONTARA .. '; sleep 1; done' }

config.set_environment_variables = {
  -- Pictures through the Kitty protocol (turned on below).
  SONTARA_GRAPHICS = 'kitty',
  -- `tab news` inside Sontara opens a pane beside it, since there is no
  -- tab bar to show new tabs.
  SONTARA_WEZTERM_SPLIT = '1',
}
config.enable_kitty_graphics = true

-- Kiosk look: fullscreen, nothing around the terminal.
config.enable_tab_bar = false
config.window_decorations = 'NONE'
config.window_padding = { left = 0, right = 0, top = 0, bottom = 0 }
config.window_close_confirmation = 'NeverPrompt'
config.audible_bell = 'Disabled'
config.check_for_updates = false
config.hide_mouse_cursor_when_typing = true
config.adjust_window_size_when_changing_font_size = false

wezterm.on('gui-startup', function(cmd)
  local _, _, window = wezterm.mux.spawn_window(cmd or {})
  window:gui_window():toggle_fullscreen()
end)

-- The dense three-column layout wants about 160x40 cells. 12pt fills a
-- 1920x1080 panel with room to spare; Ctrl+= and Ctrl+- adjust it.
config.font = wezterm.font_with_fallback { 'JetBrains Mono', 'DejaVu Sans Mono' }
config.font_size = 12.0

-- Amber on charcoal. The background matches what Sontara assumes when it
-- has to paint a solid background behind a picture (Sixel). The palette's
-- cyan slots are amber, so nothing on the device is ever cyan.
local amber = '#ffaa00'
config.colors = {
  foreground = '#dadad4',
  background = '#141414',
  cursor_bg = amber,
  cursor_fg = '#141414',
  cursor_border = amber,
  selection_bg = '#4a3500',
  selection_fg = '#ffffff',
  split = '#444444',
  ansi = { '#141414', '#ff5454', '#26d07c', amber, '#5ca6ff', '#c480ff', '#d9a441', '#dadad4' },
  brights = { '#767676', '#ff7a7a', '#5ee0a0', '#ffc44d', '#8cc0ff', '#d8a8ff', '#f0c060', '#ffffff' },
}
-- Panes that aren't focused dim slightly, so it's clear where keys go.
config.inactive_pane_hsb = { saturation = 0.9, brightness = 0.7 }

-- Only the keys the device needs. Sontara uses Tab, Ctrl+K, arrows and
-- letters itself, so none of these clash.
config.disable_default_key_bindings = true
config.keys = {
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
  { key = 'Enter', mods = 'CTRL|SHIFT', action = act.SplitVertical { args = { '/bin/bash', '-l' } } },
  { key = 'r', mods = 'CTRL|SHIFT', action = act.ReloadConfiguration },
}

return config
