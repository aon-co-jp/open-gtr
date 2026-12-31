//! Voices registered by the administrator: up to 7 sample files each, and phrases to read.
//! 管理者が登録する声。音声の合成そのものは GTR_VOICE_CMD のローカルプログラムが行う。
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MAX_SAMPLES: u32 = 7;
pub const SAMPLE_LIMIT: usize = 20 << 20;
const MAX_VOICES: usize = 50;
const MAX_PHRASES: usize = 100;
const EXTENSIONS: &[&str] = &[
    "wav", "mp3", "m4a", "ogg", "opus", "flac", "webm", "aac", "wma", "aiff", "aif",
    "mp4", "m4v", "mov", "mkv", "avi", "wmv", "flv", "mpg", "mpeg", "3gp", "ts",
];

#[derive(Serialize, Deserialize, Default)]
pub struct Voice {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub files: u32,
    #[serde(default)]
    pub phrases: Vec<String>,
}

pub struct Store(pub PathBuf);

fn id_ok(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Store {
    fn folder(&self, id: &str) -> Result<PathBuf, String> {
        let dir = self.0.join(id);
        if id_ok(id) && dir.join("voice.json").is_file() { Ok(dir) } else { Err("その声はありません".into()) }
    }

    pub fn get(&self, id: &str) -> Result<Voice, String> {
        let text = std::fs::read_to_string(self.folder(id)?.join("voice.json")).map_err(|e| e.to_string())?;
        let mut v: Voice = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let dir = self.folder(id)?;
        v.files = (1..=MAX_SAMPLES).filter(|i| EXTENSIONS.iter().any(|e| dir.join(format!("sample{i}.{e}")).is_file())).count() as u32;
        Ok(v)
    }

    fn save(&self, v: &Voice) -> Result<(), String> {
        let text = serde_json::to_string(v).map_err(|e| e.to_string())?;
        std::fs::write(self.0.join(&v.id).join("voice.json"), text).map_err(|e| e.to_string())
    }

    pub fn list(&self) -> Vec<Voice> {
        let mut all: Vec<Voice> = std::fs::read_dir(&self.0).into_iter().flatten().flatten().filter_map(|e| self.get(&e.file_name().to_string_lossy()).ok()).collect();
        all.sort_by(|a, b| a.name.cmp(&b.name));
        all
    }

    pub fn create(&self, name: &str, consent: bool) -> Result<String, String> {
        let name = name.trim();
        if !consent {
            return Err("本人または許可を得た声だけ登録できます".into());
        }
        if name.is_empty() || name.chars().count() > 60 {
            return Err("声の名前は1〜60文字です".into());
        }
        if self.list().len() >= MAX_VOICES {
            return Err("声は50件までです".into());
        }
        let mut bytes = [0u8; 8];
        getrandom::getrandom(&mut bytes).map_err(|e| e.to_string())?;
        let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        std::fs::create_dir_all(self.0.join(&id)).map_err(|e| e.to_string())?;
        self.save(&Voice { id: id.clone(), name: name.into(), ..Default::default() })?;
        Ok(id)
    }

    pub fn add_sample(&self, id: &str, index: u32, ext: &str, data: &[u8]) -> Result<(), String> {
        let ext = ext.to_ascii_lowercase();
        if !(1..=MAX_SAMPLES).contains(&index) {
            return Err("音声ファイルは7本までです".into());
        }
        if !EXTENSIONS.contains(&ext.as_str()) || data.is_empty() || data.len() > SAMPLE_LIMIT {
            return Err("音声か動画のファイル(20MBまで)を選んでください".into());
        }
        let dir = self.folder(id)?;
        for e in EXTENSIONS {
            let _ = std::fs::remove_file(dir.join(format!("sample{index}.{e}")));
        }
        std::fs::write(dir.join(format!("sample{index}.{ext}")), data).map_err(|e| e.to_string())
    }

    pub fn add_phrase(&self, id: &str, text: &str) -> Result<(), String> {
        let text = text.trim();
        let mut v = self.get(id)?;
        if text.is_empty() || text.chars().count() > 500 || v.phrases.len() >= MAX_PHRASES {
            return Err("言葉は1〜500文字、100件までです".into());
        }
        v.phrases.push(text.into());
        self.save(&v)
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        std::fs::remove_dir_all(self.folder(id)?).map_err(|e| e.to_string())
    }

    /// Runs `program <voice folder> <text file> <output.wav>` and returns the WAV.
    pub fn speak(&self, id: &str, index: usize, program: &str) -> Result<Vec<u8>, String> {
        if program.is_empty() {
            return Err("音声合成エンジンが未設定です(GTR_VOICE_CMD)".into());
        }
        let v = self.get(id)?;
        let text = v.phrases.get(index).ok_or("その言葉はありません")?;
        let dir = self.folder(id)?;
        let (input, output) = (dir.join("text.txt"), dir.join("output.wav"));
        std::fs::write(&input, text).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&output);
        let status = std::process::Command::new(program)
            .args([dir.as_path(), Path::new(&input), Path::new(&output)])
            .stdin(std::process::Stdio::null())
            .status()
            .map_err(|_| "音声合成エンジンを起動できません")?;
        if !status.success() {
            return Err("音声合成に失敗しました".into());
        }
        std::fs::read(&output).map_err(|_| "音声ができませんでした".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seven_samples_consent_and_no_path_tricks() {
        let dir = std::env::temp_dir().join(format!("gtr-voice-test-{}", std::process::id()));
        let store = Store(dir.clone());
        assert!(store.create("a", false).is_err());
        let id = store.create("声", true).unwrap();
        for i in 1..=7 {
            store.add_sample(&id, i, ["WAV", "mp4", "opus", "mov", "mkv", "mp3", "webm"][i as usize - 1], b"x").unwrap();
        }
        assert!(store.add_sample(&id, 8, "wav", b"x").is_err());
        assert!(store.add_sample(&id, 1, "exe", b"x").is_err());
        assert!(store.add_sample("../../etc", 1, "wav", b"x").is_err());
        store.add_phrase(&id, "おはよう").unwrap();
        let v = store.get(&id).unwrap();
        assert_eq!((v.files, v.phrases.len()), (7, 1));
        assert!(store.speak(&id, 0, "").is_err());
        store.delete(&id).unwrap();
        assert!(store.list().is_empty());
        std::fs::remove_dir(dir).unwrap();
    }
}
