//! The file manager: browse, drop files from the desktop to send them,
//! download, rename, delete (to the panel's trash), unzip, new folder.

use crate::state;
use amp_client::{DirEntry, InstanceApi, Transfer, join_path, parent_path};
use prism::Element;
use prism::prelude::*;
use prism::ui::{self, Theme};
use prism::{Menu, MenuItem};
use rust_i18n::t;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Up,
    Down,
}

struct Job {
    name: String,
    direction: Direction,
    transfer: Transfer,
    error: Option<String>,
    finished: bool,
}

/// An inline prompt (Prism alerts have no text field).
enum Prompt {
    NewFolder(String),
    Rename {
        path: String,
        is_dir: bool,
        name: String,
    },
}

pub struct Files {
    api: InstanceApi,
    dir: String,
    entries: Vec<DirEntry>,
    loading: bool,
    error: Option<String>,
    jobs: Vec<Job>,
    prompt: Option<Prompt>,
    ticking: bool,
}

impl Files {
    pub fn new(api: InstanceApi, cx: &mut Context<Self>) -> Self {
        let mut me = Files {
            api,
            dir: String::new(),
            entries: Vec::new(),
            loading: true,
            error: None,
            jobs: Vec::new(),
            prompt: None,
            ticking: false,
        };
        me.load(cx);
        me
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        let (api, dir) = (self.api.clone(), self.dir.clone());
        state::run_bg(
            cx,
            move || api.list_dir(&dir),
            move |s, r, _| {
                s.loading = false;
                match r {
                    Ok(list) => {
                        s.entries = list;
                        s.error = None;
                    }
                    Err(e) => s.error = Some(state::describe(&e)),
                }
            },
        );
    }

    fn open(&mut self, dir: String, cx: &mut Context<Self>) {
        self.dir = dir;
        self.entries.clear();
        self.prompt = None;
        self.load(cx);
    }

    /// Runs a quick action, then reloads the folder.
    fn action(
        &mut self,
        cx: &mut Context<Self>,
        done: impl Into<String>,
        work: impl FnOnce(&InstanceApi) -> Result<(), amp_client::Error> + Send + 'static,
    ) {
        let done = done.into();
        let api = self.api.clone();
        state::run_bg(
            cx,
            move || work(&api),
            move |s, r, cx| {
                match r {
                    Ok(()) => state::toast_ok(cx, done),
                    Err(e) => state::toast_error(cx, state::describe(&e)),
                }
                s.load(cx);
            },
        );
    }

    /// Re-renders while transfers run, so the bars move.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.sleep(Duration::from_millis(250)).await;
                let running = cx.update_entity(&this, |s, _| s.jobs.iter().any(|j| !j.finished));
                match running {
                    Some(true) => {}
                    Some(false) => {
                        cx.update_entity(&this, |s, _| s.ticking = false);
                        return;
                    }
                    None => return,
                }
            }
        })
        .cancel_on_release();
    }

    fn upload(&mut self, files: Vec<(PathBuf, String)>, cx: &mut Context<Self>) {
        let (files, folders): (Vec<_>, Vec<_>) = files.into_iter().partition(|(p, _)| !p.is_dir());
        if !folders.is_empty() {
            state::toast_error(cx, t!("files.folders_not_supported"));
        }
        for (local, name) in files {
            let transfer = Transfer::new();
            let remote = join_path(&self.dir, &name);
            self.jobs.push(Job {
                name: name.clone(),
                direction: Direction::Up,
                transfer: transfer.clone(),
                error: None,
                finished: false,
            });
            let api = self.api.clone();
            let t2 = transfer.clone();
            state::run_bg(
                cx,
                move || api.upload(&local, &remote, &t2),
                move |s, r, cx| {
                    if let Some(job) = s.jobs.iter_mut().find(|j| j.transfer.ptr_eq(&transfer)) {
                        job.finished = true;
                        job.error = r.as_ref().err().map(state::describe);
                    }
                    if r.is_ok() {
                        state::toast_ok(cx, t!("files.uploaded", name = name));
                    }
                    s.load(cx);
                },
            );
        }
        self.tick(cx);
    }

    fn download(&mut self, entry: &DirEntry, cx: &mut Context<Self>) {
        let remote = join_path(&self.dir, &entry.filename);
        let name = entry.filename.clone();
        let size = entry.size_bytes;
        let transfer = Transfer::new();
        self.jobs.push(Job {
            name: name.clone(),
            direction: Direction::Down,
            transfer: transfer.clone(),
            error: None,
            finished: false,
        });
        let api = self.api.clone();
        let tmp_dir = std::env::temp_dir().join("panelkit");
        let local = tmp_dir.join(&name);
        let t2 = transfer.clone();
        cx.spawn(async move |this, cx| {
            let l2 = local.clone();
            let r = cx
                .background(move || {
                    std::fs::create_dir_all(&tmp_dir)?;
                    api.download(&remote, size, &l2, &t2)
                })
                .await;
            cx.update_entity(&this, |s, _| {
                if let Some(job) = s.jobs.iter_mut().find(|j| j.transfer.ptr_eq(&transfer)) {
                    job.finished = true;
                    job.error = r.as_ref().err().map(state::describe);
                }
            });
            if r.is_err() {
                return;
            }
            // The system's save panel: the user picks where to keep it.
            match cx.save_file(SaveFile::path(local.clone()).name(name)).await {
                Ok(Some(saved)) => {
                    if let Some(path) = saved.path {
                        cx.update(|app| app.reveal_path(path));
                    }
                }
                Ok(None) => {}
                Err(e) => cx.update(|app| {
                    state::toast_error(app, t!("files.save_failed", error = format!("{e:?}")))
                }),
            }
            let _ = std::fs::remove_file(&local);
        })
        .cancel_on_release();
        self.tick(cx);
    }

    fn pick_and_upload(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Ok(files) = cx.pick_files(PickFiles::new().multiple()).await {
                let list: Vec<(PathBuf, String)> = files
                    .into_iter()
                    .map(|f| (PathBuf::from(f.path), f.name))
                    .collect();
                if !list.is_empty() {
                    cx.update_entity(&this, |s, cx| s.upload(list, cx));
                }
            }
        });
    }

    fn submit_prompt(&mut self, cx: &mut Context<Self>) {
        let Some(prompt) = self.prompt.take() else {
            return;
        };
        match prompt {
            Prompt::NewFolder(name) => {
                let name = name.trim().to_string();
                if name.is_empty() {
                    return;
                }
                let path = join_path(&self.dir, &name);
                self.action(cx, t!("files.folder_created"), move |api| {
                    api.create_dir(&path)
                });
            }
            Prompt::Rename { path, is_dir, name } => {
                let name = name.trim().to_string();
                if name.is_empty() {
                    return;
                }
                self.action(cx, t!("files.renamed"), move |api| {
                    if is_dir {
                        api.rename_dir(&path, &name)
                    } else {
                        api.rename_file(&path, &name)
                    }
                });
            }
        }
    }

    fn confirm_trash(&mut self, entry: DirEntry, cx: &mut Context<Self>) {
        let path = join_path(&self.dir, &entry.filename);
        let entity = cx.entity();
        cx.show_alert(
            prism::Alert::new(t!("common.delete_named", name = entry.filename))
                .message(t!("files.trash_message"))
                .destructive(
                    t!("common.delete"),
                    std::rc::Rc::new(move |_: &ClickEvent, app: &mut App| {
                        let (path, is_dir) = (path.clone(), entry.is_directory);
                        entity.update(app, |s, cx| {
                            s.action(cx, t!("files.deleted"), move |api| {
                                if is_dir {
                                    api.trash_dir(&path)
                                } else {
                                    api.trash_file(&path)
                                }
                            })
                        });
                    }),
                )
                .cancel(t!("common.cancel")),
        );
    }

    fn row(&self, e: &DirEntry, cx: &mut Context<Self>) -> Element {
        let t = Theme::of(cx);
        let path = join_path(&self.dir, &e.filename);
        let (e1, e2, e3) = (e.clone(), e.clone(), e.clone());
        let p_extract = path.clone();
        let mut menu = Menu::new();
        if !e.is_directory {
            menu = menu.item(
                MenuItem::new(t!("files.download"))
                    .on_select(cx.listener(move |this, _, cx| this.download(&e1, cx))),
            );
        }
        if e.is_archive {
            let dir = self.dir.clone();
            menu = menu.item(MenuItem::new(t!("files.extract")).on_select(cx.listener(
                move |this, _, cx| {
                    let (archive, dest) = (p_extract.clone(), dir.clone());
                    this.action(cx, t!("files.extracted"), move |api| {
                        api.extract(&archive, Some(&dest))
                    });
                },
            )));
        }
        let p_rename = path.clone();
        menu = menu
            .item(
                MenuItem::new(t!("files.rename")).on_select(cx.listener(move |this, _, _| {
                    this.prompt = Some(Prompt::Rename {
                        path: p_rename.clone(),
                        is_dir: e2.is_directory,
                        name: e2.filename.clone(),
                    });
                })),
            )
            .separator()
            .item(
                MenuItem::new(t!("common.delete"))
                    .on_select(cx.listener(move |this, _, cx| this.confirm_trash(e3.clone(), cx))),
            );

        let icon = if e.is_directory {
            "folder.fill"
        } else if e.is_archive && !cfg!(windows) {
            // Windows' icon font has no zipper document: plain doc there.
            "doc.zipper"
        } else {
            "doc"
        };
        let open_dir = e.is_directory.then(|| path.clone());
        div()
            .flex_row()
            .items_center()
            .gap(10.)
            .px(12.)
            .py(8.)
            .rounded(8.)
            .hover(move |s| s.bg(t.surface_alt))
            .cursor(Cursor::Pointer)
            .map(|d| match open_dir {
                // A folder opens; a file shows its actions (no surprise multi-GB download).
                Some(dir) => d.on_click(cx.listener(move |this, _, cx| this.open(dir.clone(), cx))),
                None => d.on_click_menu(menu.clone()),
            })
            .context_menu(menu.clone())
            .child(image(icon).text_color(t.muted))
            .child(text(e.filename.clone()).text_size(14.).flex_1().truncate())
            .child(
                text(if e.is_directory {
                    String::new()
                } else {
                    state::bytes(e.size_bytes)
                })
                .text_size(12.)
                .text_color(t.muted)
                .w(px(80.))
                .text_right()
                .tabular_nums(),
            )
            .child(
                text(state::when(cx, e.modified))
                    .text_size(12.)
                    .text_color(t.muted)
                    .w(px(120.))
                    .text_right(),
            )
            .child(crate::theme::menu_button(cx, "•••", true).on_click_menu(menu))
            .into_element()
    }
}

impl Render for Files {
    fn render(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);

        // Breadcrumb: Root › config › foo
        let mut crumbs = div()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(2.)
            .ml(-8.)
            .child(
                ui::button(t!("files.root"))
                    .small()
                    .ghost()
                    .on_click(cx.listener(|this, _, cx| this.open(String::new(), cx))),
            );
        let mut acc = String::new();
        for part in self.dir.split('/').filter(|p| !p.is_empty()) {
            acc = join_path(&acc, part);
            let target = acc.clone();
            crumbs = crumbs
                .child(text("›").text_size(14.).text_color(t.muted))
                .child(
                    ui::button(part.to_string())
                        .small()
                        .ghost()
                        .on_click(cx.listener(move |this, _, cx| this.open(target.clone(), cx))),
                );
        }

        let toolbar = div()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(8.)
            .child(crumbs)
            .child(div().flex_1())
            .when(!self.dir.is_empty(), |d| {
                d.child(
                    ui::button(t!("files.parent"))
                        .small()
                        .ghost()
                        .on_click(cx.listener(|this, _, cx| {
                            let up = parent_path(&this.dir);
                            this.open(up, cx);
                        })),
                )
            })
            .child(
                ui::button(t!("files.new_folder"))
                    .small()
                    .ghost()
                    .on_click(cx.listener(|this, _, _| {
                        this.prompt = Some(Prompt::NewFolder(String::new()));
                    })),
            )
            .child(
                ui::button(t!("common.refresh"))
                    .small()
                    .ghost()
                    .on_click(cx.listener(|this, _, cx| this.load(cx))),
            )
            .child(
                ui::button(t!("files.upload"))
                    .small()
                    .on_click(cx.listener(|this, _, cx| this.pick_and_upload(cx))),
            );

        let mut col = div().flex_1().gap(10.).child(toolbar);

        if let Some(prompt) = &self.prompt {
            let (label, value) = match prompt {
                Prompt::NewFolder(v) => (t!("files.new_folder_name"), v.clone()),
                Prompt::Rename { name, .. } => (t!("files.new_name"), name.clone()),
            };
            col = col.child(
                state::card(&t).child(
                    div()
                        .flex_row()
                        .items_end()
                        .gap(8.)
                        .child(
                            div().flex_1().child(
                                ui::text_field(label, value)
                                    .on_input(cx.listener(|this, e: &InputEvent, _| {
                                        match &mut this.prompt {
                                            Some(Prompt::NewFolder(v)) => *v = e.value.clone(),
                                            Some(Prompt::Rename { name, .. }) => {
                                                *name = e.value.clone()
                                            }
                                            None => {}
                                        }
                                    }))
                                    .on_submit(cx.listener(|this, _, cx| this.submit_prompt(cx))),
                            ),
                        )
                        .child(
                            ui::button(t!("common.cancel"))
                                .secondary()
                                .on_click(cx.listener(|this, _, _| this.prompt = None)),
                        )
                        .child(
                            ui::button(t!("files.confirm"))
                                .on_click(cx.listener(|this, _, cx| this.submit_prompt(cx))),
                        ),
                ),
            );
        }

        // Transfers in progress (and failed ones, until dismissed).
        let visible: Vec<&Job> = self
            .jobs
            .iter()
            .filter(|j| !j.finished || j.error.is_some())
            .collect();
        if !visible.is_empty() {
            let rows: Vec<Element> = visible
                .iter()
                .map(|j| {
                    let arrow = if j.direction == Direction::Up {
                        "↑"
                    } else {
                        "↓"
                    };
                    let detail = match &j.error {
                        Some(e) => e.clone(),
                        None => format!(
                            "{} / {}",
                            state::bytes(j.transfer.done()),
                            state::bytes(j.transfer.total())
                        ),
                    };
                    div()
                        .gap(4.)
                        .child(
                            div()
                                .flex_row()
                                .gap(8.)
                                .child(
                                    text(format!("{arrow} {}", j.name))
                                        .text_size(14.)
                                        .flex_1()
                                        .truncate()
                                        .text_size(13.),
                                )
                                .child(text(detail).text_size(12.).text_color(
                                    if j.error.is_some() { t.danger } else { t.muted },
                                )),
                        )
                        .when(j.error.is_none(), |d| {
                            d.child(progress(j.transfer.fraction() as f64))
                        })
                        .into_element()
                })
                .collect();
            col = col.child(
                state::card(&t)
                    .gap(10.)
                    .child(
                        div()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(text(t!("files.transfers")).text_size(14.).semibold())
                            .child(ui::button(t!("files.cancel_all")).small().ghost().on_click(
                                cx.listener(|this, _, _| {
                                    for j in &this.jobs {
                                        j.transfer.cancel();
                                    }
                                    this.jobs.clear();
                                }),
                            )),
                    )
                    .children(rows),
            );
        }

        let mut list = scroll().id("files-list").flex_1().min_h(px(240.)).gap(0.);
        if let Some(err) = &self.error {
            list = list.child(text(err.clone()).text_size(14.).text_color(t.danger).p(12.));
        } else if self.loading && self.entries.is_empty() {
            list = list.child(div().items_center().p(30.).child(ui::spinner()));
        } else if self.entries.is_empty() {
            list = list.child(
                text(t!("files.empty"))
                    .text_size(14.)
                    .text_color(t.muted)
                    .p(16.),
            );
        } else {
            let rows: Vec<Element> = self
                .entries
                .iter()
                .enumerate()
                .flat_map(|(i, e)| {
                    let line = (i > 0).then(|| {
                        div()
                            .w_full()
                            .flex_shrink_0()
                            .px(12.)
                            .child(div().w_full().h(px(1.)).bg(t.border))
                            .into_element()
                    });
                    line.into_iter().chain(std::iter::once(self.row(e, cx)))
                })
                .collect();
            list = list.children(rows);
        }

        // The whole list is a drop zone: files from the Finder / Explorer land in this folder.
        let target = if self.dir.is_empty() {
            t!("files.root_target").into_owned()
        } else {
            self.dir.clone()
        };
        col.child(
            div()
                .flex_1()
                .rounded(12.)
                .border(1.)
                .border_color(t.border)
                .bg(t.surface)
                .p(6.)
                .drop_hover(move |s| s.border_color(t.accent).bg(t.surface_alt))
                .on_drop_files(
                    Vec::<String>::new(),
                    cx.listener(|this, e: &FileDropEvent, cx| {
                        let list: Vec<(PathBuf, String)> = e
                            .files
                            .iter()
                            .map(|f| (PathBuf::from(&f.path), f.name.clone()))
                            .collect();
                        this.upload(list, cx);
                    }),
                )
                .on_drop_error(cx.listener(|_, e: &DropErrorEvent, cx| {
                    state::toast_error(cx, t!("files.drop_refused", reason = e.reason));
                }))
                .child(list),
        )
        .child(
            text(t!("files.tip", target = target))
                .text_size(12.)
                .text_color(t.muted),
        )
    }
}
