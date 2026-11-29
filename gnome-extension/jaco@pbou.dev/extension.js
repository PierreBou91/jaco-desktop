// Jaco top bar button: shows the dictation daemon's state and toggles dictation on click.
// It talks to the daemon over D-Bus (dev.pbou.Jaco on the session bus), like the keyboard shortcut.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GObject from 'gi://GObject';
import St from 'gi://St';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';

const BUS_NAME = 'dev.pbou.Jaco';
const OBJECT_PATH = '/dev/pbou/Jaco';
const JacoProxy = Gio.DBusProxy.makeProxyWrapper(`
<node>
  <interface name="dev.pbou.Jaco">
    <method name="Toggle"/>
    <property name="State" type="s" access="read"/>
    <property name="LastMessage" type="s" access="read"/>
  </interface>
</node>`);

const ORANGE = '#FF8A4C'; // Jaco's accent
const RED = '#E5484D';

// Per daemon state: icon colour (null: the panel's own), opacity, pulsing, tooltip.
const LOOKS = {
    absent: {color: null, opacity: 110, pulse: false, tip: 'Jaco is not running'},
    loading: {color: null, opacity: 180, pulse: true, tip: 'Jaco is loading the model: you can already dictate'},
    idle: {color: null, opacity: 255, pulse: false, tip: 'Jaco: click or Super+Alt+Space to dictate, right click for settings'},
    recording: {color: ORANGE, opacity: 255, pulse: false, tip: 'Jaco is listening: click to stop'},
    transcribing: {color: ORANGE, opacity: 255, pulse: true, tip: 'Jaco is transcribing'},
    error: {color: RED, opacity: 255, pulse: false, tip: null}, // tip: the daemon's message
    nomodel: {color: null, opacity: 110, pulse: false, tip: 'Jaco has no model yet: right click to open its settings'},
};

const JacoButton = GObject.registerClass(
class JacoButton extends PanelMenu.Button {
    _init() {
        super._init(0.5, 'Jaco', true); // no menu: a menu would take keyboard focus
        this.can_focus = false;
        this._icon = new St.Icon({
            icon_name: 'audio-input-microphone-symbolic',
            style_class: 'system-status-icon',
        });
        this.add_child(this._icon);
        this._tooltip = new St.Label({style_class: 'jaco-tooltip', visible: false});
        Main.layoutManager.addTopChrome(this._tooltip);
        this.connect('notify::hover', () => this._updateTooltip());

        this._proxy = null;
        this._state = 'absent';
        this._watch = Gio.bus_watch_name(Gio.BusType.SESSION, BUS_NAME, Gio.BusNameWatcherFlags.NONE,
            () => this._onAppeared(), () => this._onVanished());
        this._show();
    }

    _onAppeared() {
        new JacoProxy(Gio.DBus.session, BUS_NAME, OBJECT_PATH, (proxy, error) => {
            if (error) {
                console.error(`Jaco: cannot reach the daemon: ${error.message}`);
                return;
            }
            this._proxy = proxy;
            this._propsId = proxy.connect('g-properties-changed', () => this._readState());
            this._readState();
        });
    }

    _onVanished() {
        if (this._proxy && this._propsId)
            this._proxy.disconnect(this._propsId);
        this._proxy = null;
        this._state = 'absent';
        this._show();
    }

    _readState() {
        const state = this._proxy?.State;
        this._state = state in LOOKS ? state : 'idle';
        this._show();
    }

    _show() {
        const look = LOOKS[this._state];
        this._icon.style = look.color ? `color: ${look.color};` : null;
        this._icon.remove_all_transitions();
        this._icon.opacity = look.opacity;
        if (look.pulse) {
            this._icon.ease({
                opacity: 90,
                duration: 600,
                mode: Clutter.AnimationMode.EASE_IN_OUT_QUAD,
                autoReverse: true,
                repeatCount: -1,
            });
        }
        this._updateTooltip();
    }

    _tipText() {
        const look = LOOKS[this._state];
        return look.tip ?? (this._proxy?.LastMessage || 'Jaco: something went wrong');
    }

    _updateTooltip() {
        if (!this.hover && this._state !== 'error') {
            this._tooltip.hide();
            return;
        }
        this._tooltip.text = this._tipText();
        this._tooltip.show();
        const [x, y] = this.get_transformed_position();
        const [w, h] = this.get_transformed_size();
        const monitor = Main.layoutManager.primaryMonitor;
        const left = Math.min(x + w / 2 - this._tooltip.width / 2,
            monitor.x + monitor.width - this._tooltip.width - 8);
        this._tooltip.set_position(Math.max(monitor.x + 8, Math.round(left)), Math.round(y + h + 6));
    }

    vfunc_event(event) {
        const type = event.type();
        const button = type === Clutter.EventType.BUTTON_PRESS ? event.get_button() : 0;
        if (button === Clutter.BUTTON_PRIMARY || type === Clutter.EventType.TOUCH_BEGIN) {
            this._proxy?.ToggleRemote(() => {});
            return Clutter.EVENT_STOP;
        }
        if (button === Clutter.BUTTON_SECONDARY) {
            // The settings window, through its launcher entry (scripts/desktop-entry.sh).
            const app = Gio.DesktopAppInfo.new('dev.pbou.Jaco.Settings.desktop');
            if (app)
                app.launch([], global.create_app_launch_context(0, -1));
            else
                console.warn('Jaco: no dev.pbou.Jaco.Settings.desktop (run scripts/desktop-entry.sh install)');
            return Clutter.EVENT_STOP;
        }
        return Clutter.EVENT_PROPAGATE;
    }

    destroy() {
        Gio.bus_unwatch_name(this._watch);
        if (this._proxy && this._propsId)
            this._proxy.disconnect(this._propsId);
        this._proxy = null;
        this._tooltip.destroy();
        super.destroy();
    }
});

export default class JacoExtension extends Extension {
    enable() {
        this._button = new JacoButton();
        Main.panel.addToStatusArea(this.uuid, this._button, 0, 'right');
    }

    disable() {
        this._button?.destroy();
        this._button = null;
    }
}
