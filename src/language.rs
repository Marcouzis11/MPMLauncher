use crate::{files, progress::Progress};
use anyhow::Result;
use std::{borrow::Cow, fs, path::Path};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Spanish,
    English,
}

impl Language {
    pub fn load(data: &Path) -> Self {
        match fs::read_to_string(data.join("language.txt")) {
            Ok(value) if value.trim() == "en" => Self::English,
            _ => Self::Spanish,
        }
    }

    pub fn save(self, data: &Path) -> Result<()> {
        files::atomic_write(&data.join("language.txt"), self.text("es", "en").as_bytes())
    }

    pub fn other(self) -> Self {
        match self {
            Self::Spanish => Self::English,
            Self::English => Self::Spanish,
        }
    }

    pub fn text<'a>(self, spanish: &'a str, english: &'a str) -> &'a str {
        match self {
            Self::Spanish => spanish,
            Self::English => english,
        }
    }
}

pub struct Message {
    spanish: Cow<'static, str>,
    english: Cow<'static, str>,
    pub detail: Option<String>,
    pub progress: Option<Progress>,
}

impl Message {
    pub fn new(
        spanish: impl Into<Cow<'static, str>>,
        english: impl Into<Cow<'static, str>>,
    ) -> Self {
        Self {
            spanish: spanish.into(),
            english: english.into(),
            detail: None,
            progress: None,
        }
    }

    pub fn with_detail(mut self, detail: String) -> Self {
        self.detail = Some(detail);
        self
    }

    pub fn with_progress(mut self, progress: Progress) -> Self {
        self.progress = Some(progress);
        self
    }

    pub fn text(&self, language: Language) -> &str {
        language.text(&self.spanish, &self.english)
    }
}

pub fn without_accents(text: String) -> String {
    if text.is_ascii() {
        return text;
    }
    text.chars()
        .filter_map(|character| {
            Some(match character {
                'á' | 'à' | 'â' | 'ä' | 'ã' => 'a',
                'é' | 'è' | 'ê' | 'ë' => 'e',
                'í' | 'ì' | 'î' | 'ï' => 'i',
                'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
                'ú' | 'ù' | 'û' | 'ü' => 'u',
                'ñ' => 'n',
                'Á' | 'À' | 'Â' | 'Ä' | 'Ã' => 'A',
                'É' | 'È' | 'Ê' | 'Ë' => 'E',
                'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
                'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ' => 'O',
                'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
                'Ñ' => 'N',
                '\u{0300}'..='\u{036f}' => return None,
                _ => character,
            })
        })
        .collect()
}
