"""What the settings window has of the weird part."""
from stareback import autostart, weird


def test_forgetting_deletes_the_file_and_its_half_written_copy(tmp_path):
    file = tmp_path / "state.json"
    assert not weird.forget(file)
    file.write_text("{}")
    file.with_suffix(".tmp").write_text("{")
    assert weird.forget(file) and list(tmp_path.iterdir()) == []


def test_the_file_is_the_one_the_wallpaper_writes(monkeypatch, tmp_path):
    monkeypatch.setenv("XDG_DATA_HOME", str(tmp_path))
    assert weird.state_path() == tmp_path / "stareback" / "state.json"      # weird/state.rs: default_path


def test_the_button_runs_out_of_words_and_repeats_the_last():
    assert weird.button_line(1).startswith("You pressed the button")
    assert weird.button_line(500) == weird.button_line(len(weird.BUTTON))


def test_it_starts_the_installed_program(monkeypatch):
    monkeypatch.setattr(autostart.shutil, "which", lambda name: None)
    assert autostart.command() == ["/usr/bin/stareback"]
