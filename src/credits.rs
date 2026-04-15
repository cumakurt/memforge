//! Maintainer and project metadata (contact, repository).

use serde::Serialize;

use crate::kernel::proc::SystemSnapshot;

pub const AUTHOR_NAME: &str = "Cuma KURT";
pub const AUTHOR_EMAIL: &str = "cumakurt@gmail.com";
pub const AUTHOR_LINE: &str = "Cuma KURT <cumakurt@gmail.com>";
pub const LINKEDIN_URL: &str = "https://www.linkedin.com/in/cuma-kurt-34414917/";
pub const REPOSITORY_URL: &str = "https://github.com/cumakurt/memforge";

pub const SHORT_ABOUT: &str = "MemForge — Linux memory acquisition tool focused on dumping.";

pub const LONG_ABOUT: &str = concat!(
    "MemForge captures physical or process memory on Linux and writes dump artifacts.\n\n",
    "Maintainer: Cuma KURT <cumakurt@gmail.com>\n",
    "Repository: https://github.com/cumakurt/memforge\n",
    "LinkedIn: https://www.linkedin.com/in/cuma-kurt-34414917/\n",
);

/// Printed by `memforge credits`.
pub const CREDITS_TEXT: &str = concat!(
    "MemForge\n",
    "========\n",
    "Maintainer/representative: Cuma KURT\n",
    "Email:    cumakurt@gmail.com\n",
    "GitHub:   https://github.com/cumakurt/memforge\n",
    "LinkedIn: https://www.linkedin.com/in/cuma-kurt-34414917/\n",
);

/// Extended `memforge info` JSON: tool fields flattened alongside [`SystemSnapshot`].
#[derive(Debug, Serialize)]
pub struct InfoEnvelope {
    pub memforge_version: &'static str,
    pub maintainer: &'static str,
    pub maintainer_email: &'static str,
    pub project_repository: &'static str,
    pub maintainer_linkedin: &'static str,
    #[serde(flatten)]
    pub system: SystemSnapshot,
}

pub fn info_envelope(system: SystemSnapshot) -> InfoEnvelope {
    InfoEnvelope {
        memforge_version: env!("CARGO_PKG_VERSION"),
        maintainer: AUTHOR_NAME,
        maintainer_email: AUTHOR_EMAIL,
        project_repository: REPOSITORY_URL,
        maintainer_linkedin: LINKEDIN_URL,
        system,
    }
}

/// HTML footer fragment (static URLs; safe to embed in generated reports).
pub fn html_footer_caption() -> String {
    format!(
        r#"{AUTHOR_NAME} · <a href="{REPOSITORY_URL}" rel="noopener noreferrer">GitHub</a> · <a href="{LINKEDIN_URL}" rel="noopener noreferrer">LinkedIn</a> · <a href="mailto:{AUTHOR_EMAIL}">{AUTHOR_EMAIL}</a>"#
    )
}
