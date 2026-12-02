use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use ashpd::desktop::ResponseError;
use ashpd::desktop::file_chooser::{FileFilter, SelectedFiles};
use ashpd::desktop::open_uri::OpenURIProxy;

pub fn open_config_file(root: &Path) -> Result<Option<PathBuf>> {
    let folder = root.parent().unwrap_or_else(|| Path::new("."));
    futures::executor::block_on(async {
        let request = SelectedFiles::open_file()
            .title("Choose an Umbriel TOML file")
            .modal(true)
            .filter(FileFilter::new("TOML files").glob("*.toml"))
            .current_folder::<&Path>(Some(folder))?;
        let response = match request.send().await?.response() {
            Ok(response) => response,
            Err(ashpd::Error::Response(ResponseError::Cancelled)) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let uri = response
            .uris()
            .first()
            .context("The portal returned no file.")?;
        let path = local_path(uri.as_str())?;
        if !path.is_file() {
            bail!("The selected TOML file no longer exists.");
        }
        Ok(Some(path))
    })
}

pub fn pick_export_folder(start: &Path) -> Result<Option<PathBuf>> {
    futures::executor::block_on(async {
        let request = SelectedFiles::open_file()
            .title("Choose an export folder")
            .modal(true)
            .directory(true)
            .current_folder::<&Path>(Some(start))?;
        let response = match request.send().await?.response() {
            Ok(response) => response,
            Err(ashpd::Error::Response(ResponseError::Cancelled)) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let uri = response
            .uris()
            .first()
            .context("The portal returned no folder.")?;
        let path = local_path(uri.as_str())?;
        if !path.is_dir() {
            bail!("The selected path is not a folder.");
        }
        Ok(Some(path))
    })
}

pub fn open_uri(uri: &str) -> Result<()> {
    let scheme = url::Url::parse(uri)
        .context("The release URL is invalid.")?
        .scheme()
        .to_string();
    if scheme != "https" {
        bail!("Refusing to open a non-https link.");
    }
    let uri = ashpd::Uri::parse(uri).context("The release URL is invalid.")?;
    futures::executor::block_on(async {
        let proxy = OpenURIProxy::new()
            .await
            .context("The desktop portal is unavailable.")?;
        proxy
            .open_uri(None, &uri, Default::default())
            .await
            .context("The portal could not open the page.")?;
        Ok(())
    })
}

pub fn open_directory(path: &Path) -> Result<()> {
    futures::executor::block_on(async {
        let proxy = OpenURIProxy::new()
            .await
            .context("The desktop portal is unavailable.")?;
        proxy
            .open_directory(None, &std::fs::File::open(path)?, Default::default())
            .await
            .context("The portal could not open the directory.")?;
        Ok(())
    })
}

fn local_path(uri: &str) -> Result<PathBuf> {
    url::Url::parse(uri)
        .context("The portal returned an invalid URI.")?
        .to_file_path()
        .map_err(|()| anyhow::anyhow!("Choose a local .toml file, not a remote location."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uri_preserves_spaces_and_rejects_remote_locations() {
        let local = local_path("file:///home/user/.config/umbriel/workspace%20rules.toml").unwrap();
        assert_eq!(
            local,
            PathBuf::from("/home/user/.config/umbriel/workspace rules.toml")
        );
        assert!(local_path("https://example.com/config.toml").is_err());
    }
}
