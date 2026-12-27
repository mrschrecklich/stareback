"""settings_tk.Actions, the real adapter between the window and the system."""

import pytest

from stareback import autostart, config, control

from test_control import fake_instance

tk = pytest.importorskip("tkinter")
from stareback import settings_tk  # noqa: E402


@pytest.fixture
def actions(monkeypatch, tmp_path):
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path / "config"))
    monkeypatch.setattr(control, "default_pidfile", lambda: tmp_path / "pid")
    started = []
    monkeypatch.setattr(settings_tk, "run_detached", started.append)
    monkeypatch.setattr(autostart, "command", lambda: ["/usr/bin/stareback"])
    a = settings_tk.Actions(tmp_path / "config.ini")
    a.started = started
    return a


def test_start_runs_the_background_detached_and_replace_adds_the_flag(actions):
    actions.start()
    actions.start(replace=True)
    assert actions.started == [["/usr/bin/stareback"], ["/usr/bin/stareback", "--replace"]]


def test_save_writes_the_file_it_was_given(actions, tmp_path):
    values = dict(config.defaults(), period=30.0)
    actions.save(values)
    assert config.load(tmp_path / "config.ini") == (values, [])


def test_autostart_toggle_writes_and_removes_the_entry(actions):
    actions.set_autostart(True)
    assert actions.autostart_enabled() and "Exec=/usr/bin/stareback" in autostart.path().read_text()
    actions.set_autostart(False)
    assert not actions.autostart_enabled() and not autostart.path().exists()


def test_stop_and_running_use_the_pidfile(actions, tmp_path):
    child = fake_instance(tmp_path)
    try:
        (tmp_path / "pid").write_text(f"{child.pid}\n")
        assert actions.running() == child.pid
        actions.stop()
        assert child.wait(timeout=3) < 0 and actions.running() is None
    finally:
        if child.poll() is None:
            child.kill()


def test_stop_forces_a_hung_instance(actions, monkeypatch):
    # the window's Stop must not leave a deaf instance running
    calls = []
    monkeypatch.setattr(control, "stop_running",
                        lambda path, wait=0.0, force=False: calls.append((wait, force)) or True)
    actions.stop()
    assert calls == [(control.STOP_GRACE, True)]


def test_without_the_program_start_says_so_instead_of_failing(monkeypatch):
    monkeypatch.setattr(autostart, "command", lambda: ["/nowhere/stareback"])
    with pytest.raises(OSError):
        settings_tk.Actions().start()

    class Window:
        actions, started = settings_tk.Actions(), settings_tk.SettingsWindow.started
        settle = staticmethod(lambda: None)
    assert Window().started(False) is False


def test_without_the_program_no_copy_of_the_settings_stays(monkeypatch, tmp_path):
    monkeypatch.setattr(control, "default_pidfile", lambda: tmp_path / "pid")
    monkeypatch.setattr(autostart, "command", lambda: ["/nowhere/stareback"])
    a = settings_tk.Actions(tmp_path / "config.ini")
    for call in (lambda: a.play(config.defaults(), "dvd"), a.start):
        a.try_file().write_text("from before")
        with pytest.raises(FileNotFoundError) as e:
            call()
        assert settings_tk.why(e.value) == settings_tk.NO_PROGRAM and not a.try_file().exists()


def test_a_tried_scene_gets_the_window_s_settings_in_a_file_of_its_own(actions, tmp_path):
    values = dict(config.defaults(), real_light="night")
    actions.play(values, "real-birth")
    own = actions.pidfile.with_name("stareback-try.ini")
    assert actions.started == [["/usr/bin/stareback", "--replace", "--config", str(own), "--scene", "real-birth"]]
    assert config.load(own) == (values, []) and not (tmp_path / "config.ini").exists()
    assert own.stat().st_mode & 0o77 == 0               # it names programs you do not want mentioned
    actions.start(replace=True)
    assert not own.exists()


def test_the_program_is_asked_for_its_scenes(actions, monkeypatch, tmp_path):
    program = tmp_path / "stareback"
    program.write_text("#!/bin/sh\n[ \"$1\" = --list-scenes ] && echo 'dvd   memes   subtle   a logo'\n")
    program.chmod(0o755)
    monkeypatch.setattr(autostart, "command", lambda: [str(program)])
    assert [(s.name, s.help) for s in actions.scenes()] == [("dvd", "a logo")]
    program.write_text("#!/bin/sh\nexit 3\n")
    assert actions.scenes() == []


def test_a_background_that_has_not_written_its_pidfile_yet_is_ended_too(actions, monkeypatch):
    import subprocess
    monkeypatch.setattr(settings_tk, "run_detached", lambda cmd: subprocess.Popen(["sleep", "30"]))
    actions.start()
    first = actions.child
    actions.start(replace=True)
    second = actions.child
    assert first.wait(2) < 0 and second.poll() is None
    actions.stop()
    assert second.wait(2) < 0
