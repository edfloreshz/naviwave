use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme as _, Icon},
    prelude::FluentBuilder as _,
    *,
};

use super::tint::tint_of;
use crate::server::{Backend, COVER_SIZE, LARGE_COVER_SIZE, Problem};

pub const RADIUS: Pixels = px(6.);

const LIMIT: usize = 160;
const RETRY_AFTER: Duration = Duration::from_secs(15);
const YIELD_FOR: Duration = Duration::from_millis(200);

enum State {
    Loading,
    Ready(Arc<RenderImage>, Option<Hsla>),
    Failed,
}

struct Cover {
    state: State,
    used: u64,
}

pub struct Covers {
    backend: Backend,
    folder: Option<PathBuf>,
    kept: Option<PathBuf>,
    limit: Option<u64>,
    covers: HashMap<String, Cover>,
    missing: HashSet<String>,
    clock: u64,
    prefetch: Task<()>,
}

impl Covers {
    pub fn new(
        backend: Backend,
        folder: Option<PathBuf>,
        kept: Option<PathBuf>,
        limit: Option<u64>,
        cx: &mut Context<Self>,
    ) -> Self {
        let folder = folder.map(|folder| folder.join("covers"));
        if let Some(folder) = folder.clone() {
            cx.background_spawn(async move { prune(&folder, limit) })
                .detach();
        }
        Self {
            backend,
            folder,
            kept,
            limit,
            covers: HashMap::new(),
            missing: HashSet::new(),
            clock: 0,
            prefetch: Task::ready(()),
        }
    }

    pub fn set_limit(&mut self, limit: Option<u64>, cx: &mut Context<Self>) -> Task<u64> {
        self.prefetch = Task::ready(());
        self.limit = limit;
        let folder = self.folder.clone();
        cx.background_spawn(async move {
            folder.map_or(0, |folder| {
                prune(&folder, limit).ok();
                size_of(&folder)
            })
        })
    }

    pub fn prefetch(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        let Some(folder) = self.folder.clone() else {
            return;
        };
        let kept = self.kept.clone();
        let limit = self.limit;
        let backend = self.backend.clone();
        self.prefetch = cx.spawn(async move |this, cx| {
            let (missing, mut size) = cx
                .background_spawn({
                    let folder = folder.clone();
                    async move {
                        let mut missing = ids;
                        missing.retain(|id| {
                            let mut folders = [&folder].into_iter().chain(&kept);
                            !folders.any(|folder| file_for(folder, id).exists())
                        });
                        (missing, size_of(&folder))
                    }
                })
                .await;
            for id in missing {
                loop {
                    if limit.is_some_and(|limit| size >= limit) {
                        return;
                    }
                    let Ok(busy) = this.read_with(cx, |this, _| this.is_loading()) else {
                        return;
                    };
                    if busy {
                        cx.background_executor().timer(YIELD_FOR).await;
                        continue;
                    }
                    let file = file_for(&folder, &id);
                    if file.exists() {
                        break;
                    }
                    let bytes = backend.cover(&id, COVER_SIZE);
                    let saved = cx.background_spawn(async move {
                        let bytes = bytes.await?;
                        save(&file, &bytes)?;
                        anyhow::Ok(bytes.len() as u64)
                    });
                    match saved.await {
                        Ok(length) => size += length,
                        Err(error) if Problem::is_unreachable(&error) => {
                            cx.background_executor().timer(RETRY_AFTER).await;
                            continue;
                        }
                        Err(_) => {}
                    }
                    break;
                }
            }
        });
    }

    fn is_loading(&self) -> bool {
        let mut covers = self.covers.values();
        covers.any(|cover| matches!(cover.state, State::Loading))
    }

    pub fn file(&mut self, id: &str, cx: &mut Context<Self>) -> Option<PathBuf> {
        self.get(id, cx)?;
        self.files(id).into_iter().find(|file| file.exists())
    }

    fn files(&self, id: &str) -> Vec<PathBuf> {
        let folders = self.folder.iter().chain(&self.kept);
        folders.map(|folder| file_for(folder, id)).collect()
    }

    pub fn large(&self, id: &str, cx: &App) -> Task<Result<Arc<RenderImage>>> {
        let bytes = self.backend.cover(id, LARGE_COVER_SIZE);
        let renderer = cx.svg_renderer();
        cx.background_spawn(async move {
            let bytes = bytes.await?;
            Image::from_bytes(format_of(&bytes), bytes).to_image_data(renderer)
        })
    }

    pub fn get(&mut self, id: &str, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        self.clock += 1;
        if let Some(cover) = self.covers.get_mut(id) {
            cover.used = self.clock;
            return match &cover.state {
                State::Ready(image, _) => Some(image.clone()),
                State::Loading | State::Failed => None,
            };
        }

        self.covers.insert(
            id.to_owned(),
            Cover {
                state: State::Loading,
                used: self.clock,
            },
        );
        let id = id.to_owned();
        let backend = self.backend.clone();
        let file = self.folder.as_ref().map(|folder| file_for(folder, &id));
        let files = self.files(&id);
        let renderer = cx.svg_renderer();
        let image = cx.background_spawn({
            let id = id.clone();
            async move {
                let decode = |bytes: Vec<u8>| {
                    Image::from_bytes(format_of(&bytes), bytes).to_image_data(renderer.clone())
                };
                let mut saved = files.iter().filter_map(|file| fs::read(file).ok());
                if let Some(image) = saved.find_map(|bytes| decode(bytes).ok()) {
                    let tint = tint_of(&image);
                    return Ok((image, tint));
                }
                let bytes = backend.cover(&id, COVER_SIZE).await?;
                let image = decode(bytes.clone())?;
                if let Some(file) = file {
                    save(&file, &bytes).ok();
                }
                let tint = tint_of(&image);
                anyhow::Ok((image, tint))
            }
        });
        cx.spawn(async move |this, cx| {
            let image = image.await;
            let retry = image.as_ref().is_err_and(Problem::is_unreachable);
            let stored = this.update(cx, |this, cx| this.store(id.clone(), image.ok(), cx));
            if stored.is_err() || !retry {
                return;
            }
            cx.background_executor().timer(RETRY_AFTER).await;
            this.update(cx, |this, cx| this.forget_failed(&id, cx)).ok();
        })
        .detach();
        None
    }

    pub fn choose(&self, picture: Option<&String>, cover: Option<&String>) -> Option<String> {
        let picture = picture.filter(|id| !self.missing.contains(*id));
        picture.or(cover).cloned()
    }

    pub fn portrait(
        &mut self,
        picture: Option<&String>,
        cover: Option<&String>,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        if let Some(id) = picture {
            self.get(id, cx);
        }
        self.choose(picture, cover)
    }

    pub fn tint(&mut self, id: &str, cx: &mut Context<Self>) -> Option<Option<Hsla>> {
        self.get(id, cx);
        match self.covers.get(id)?.state {
            State::Loading => None,
            State::Ready(_, tint) => Some(tint),
            State::Failed => Some(None),
        }
    }

    pub fn saved_size(&self, cx: &App) -> Task<u64> {
        let folder = self.folder.clone();
        cx.background_spawn(async move { folder.map_or(0, |folder| size_of(&folder)) })
    }

    pub fn delete_saved(&mut self, cx: &mut Context<Self>) -> Task<u64> {
        self.clear(cx);
        cx.notify();
        let folder = self.folder.clone();
        cx.background_spawn(async move {
            folder.map_or(0, |folder| {
                fs::remove_dir_all(&folder).ok();
                size_of(&folder)
            })
        })
    }

    pub fn clear(&mut self, cx: &mut App) {
        self.prefetch = Task::ready(());
        self.missing.clear();
        for cover in self.covers.drain().map(|(_, cover)| cover) {
            if let State::Ready(image, _) = cover.state {
                cx.drop_image(image, None);
            }
        }
    }

    fn forget_failed(&mut self, id: &str, cx: &mut Context<Self>) {
        let failed = |cover: &Cover| matches!(cover.state, State::Failed);
        if self.covers.get(id).is_some_and(failed) {
            self.covers.remove(id);
            cx.notify();
        }
    }

    fn store(
        &mut self,
        id: String,
        image: Option<(Arc<RenderImage>, Option<Hsla>)>,
        cx: &mut Context<Self>,
    ) {
        match image {
            Some(_) => self.missing.remove(&id),
            None => self.missing.insert(id.clone()),
        };
        if let Some(cover) = self.covers.get_mut(&id) {
            cover.state = image.map_or(State::Failed, |(image, tint)| State::Ready(image, tint));
        }
        while self.covers.len() > LIMIT {
            let oldest = self
                .covers
                .iter()
                .filter(|(_, cover)| !matches!(cover.state, State::Loading))
                .min_by_key(|(_, cover)| cover.used)
                .map(|(id, _)| id.clone());
            let Some(cover) = oldest.and_then(|id| self.covers.remove(&id)) else {
                break;
            };
            if let State::Ready(image, _) = cover.state {
                cx.drop_image(image, None);
            }
        }
        cx.notify();
    }
}

pub fn file_for(folder: &Path, id: &str) -> PathBuf {
    let name: String = id.bytes().map(|byte| format!("{byte:02x}")).collect();
    folder.join(name)
}

pub fn save(file: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let partial = file.with_extension("partial");
    fs::write(&partial, bytes)?;
    fs::rename(partial, file)
}

fn size_of(folder: &Path) -> u64 {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    files
        .filter_map(|file| Some(file.metadata().ok()?.len()))
        .sum()
}

fn prune(folder: &Path, limit: Option<u64>) -> io::Result<()> {
    let Some(limit) = limit else {
        return Ok(());
    };
    let mut files = Vec::new();
    for file in fs::read_dir(folder)? {
        let file = file?;
        let details = file.metadata()?;
        files.push((details.modified()?, details.len(), file.path()));
    }
    files.sort();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    for (_, size, path) in files {
        if total <= limit {
            break;
        }
        fs::remove_file(path)?;
        total -= size;
    }
    Ok(())
}

fn format_of(bytes: &[u8]) -> ImageFormat {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => ImageFormat::Png,
        [b'G', b'I', b'F', ..] => ImageFormat::Gif,
        [b'R', b'I', b'F', b'F', ..] => ImageFormat::Webp,
        _ => ImageFormat::Jpeg,
    }
}

pub fn cover(covers: &Entity<Covers>, id: Option<&str>, size: Pixels, cx: &mut App) -> Div {
    let image = id.and_then(|id| covers.update(cx, |covers, cx| covers.get(id, cx)));
    tile(image, size, Corners::all(RADIUS), cx)
}

pub fn tile(
    image: Option<Arc<RenderImage>>,
    size: Pixels,
    corners: Corners<Pixels>,
    cx: &App,
) -> Div {
    rounded(div(), corners)
        .flex_none()
        .size(size)
        .overflow_hidden()
        .bg(cx.theme().muted)
        .flex()
        .items_center()
        .justify_center()
        .when(image.is_none(), |cover| {
            cover.child(
                Icon::new(IconName::Music)
                    .size(size * 0.3)
                    .text_color(cx.theme().muted_foreground.opacity(0.5)),
            )
        })
        .when_some(image, |cover, image| {
            cover.child(
                rounded(img(ImageSource::Render(image)), corners)
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
        })
}

fn rounded<T: Styled>(element: T, corners: Corners<Pixels>) -> T {
    element
        .rounded_tl(corners.top_left)
        .rounded_tr(corners.top_right)
        .rounded_bl(corners.bottom_left)
        .rounded_br(corners.bottom_right)
}
