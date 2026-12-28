use super::{Command, State};
use accesskit::{
    Action, ActionData, ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, Node,
    NodeId, Role, Tree, TreeId, TreeUpdate,
};
use accesskit_unix::Adapter;
use player_ui::{
    Action as PlayerAction, controls,
    title::{BUTTONS, Button, Layout},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender},
};

const ROOT: NodeId = NodeId(0);
const POSITION: NodeId = NodeId(1);
const VOLUME: NodeId = NodeId(2);
const WINDOW: u64 = 3;
const PLAYBACK_MENU: NodeId = NodeId(98);
const DIALOG_CLOSE: NodeId = NodeId(99);
const ROWS: u64 = 100;
const TOOLBAR: u64 = WINDOW + BUTTONS.len() as u64;

fn slider_step(id: NodeId) -> f64 {
    if id == VOLUME { 5. } else { 1. }
}

struct Activation(Arc<AtomicBool>);
impl ActivationHandler for Activation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.0.store(true, Ordering::Release);
        None
    }
}

struct Requests(SyncSender<ActionRequest>);
impl ActionHandler for Requests {
    fn do_action(&mut self, request: ActionRequest) {
        let _ = self.0.try_send(request);
    }
}

impl DeactivationHandler for Activation {
    fn deactivate_accessibility(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

pub struct Bridge {
    adapter: Adapter,
    reload: Arc<AtomicBool>,
    requests: Receiver<ActionRequest>,
    last: Option<(State, Option<bool>)>,
    focused: bool,
}

impl Default for Bridge {
    fn default() -> Self {
        let (sender, requests) = mpsc::sync_channel(32);
        let reload = Arc::new(AtomicBool::new(false));
        Self {
            adapter: Adapter::new(
                Activation(reload.clone()),
                Requests(sender),
                Activation(reload.clone()),
            ),
            reload,
            requests,
            last: None,
            focused: false,
        }
    }
}

impl Bridge {
    pub fn focus(&mut self, focused: bool) {
        if self.focused != focused {
            self.focused = focused;
            self.adapter.update_window_focus_state(focused);
        }
    }

    pub fn update(&mut self, state: &State, maximized: Option<bool>) -> Option<Command> {
        let initial = self.reload.swap(false, Ordering::Acquire);
        if initial {
            self.last = None;
        }
        if initial
            || self.last.as_ref().is_some_and(|(old, max)| {
                *max != maximized
                    || state.title != old.title
                    || state.accessible_text != old.accessible_text
                    || state.accessible_rows != old.accessible_rows
                    || state.help_open != old.help_open
                    || state.modal != old.modal
                    || state.playlist_open != old.playlist_open
                    || state.can_seek != old.can_seek
                    || progress(state) != progress(old)
                    || state.toolbar_changed(old)
            })
        {
            self.adapter.update_if_active(|| {
                self.last = Some((state.clone(), maximized));
                tree(state, maximized)
            });
        }
        let request = self.requests.try_recv().ok()?;
        self.last.as_ref()?;
        command(request, state, maximized)
    }
}

fn progress(state: &State) -> f64 {
    (state.progress * 1000.).round() / 10.
}

fn window_node(button: Button) -> NodeId {
    NodeId(WINDOW + button as u64)
}

fn tree(state: &State, maximized: Option<bool>) -> TreeUpdate {
    let mut root = Node::new(Role::Window);
    root.set_label(state.window_title());
    root.set_description(state.accessible_text.as_str());
    let mut nodes = Vec::new();
    let mut focus = ROOT;
    let mut push = |id, node| {
        root.push_child(id);
        nodes.push((id, node));
    };
    let button = |label: &str, enabled| {
        let mut node = Node::new(Role::Button);
        node.set_label(label);
        if enabled {
            node.add_action(Action::Click);
        } else {
            node.set_disabled();
        }
        node
    };
    if let Some(maximized) = maximized {
        for item in Layout::for_theme(&state.theme).buttons {
            push(window_node(item), button(item.label(maximized), true));
        }
    }
    for (id, label, value, max, enabled) in [
        (POSITION, "播放进度", progress(state), 100., state.can_seek),
        (VOLUME, "音量", f64::from(state.volume), 150., true),
    ] {
        let mut node = Node::new(Role::Slider);
        node.set_label(label);
        node.set_min_numeric_value(0.);
        node.set_max_numeric_value(max);
        node.set_numeric_value(value);
        node.set_numeric_value_step(slider_step(id));
        if enabled {
            for action in [Action::Increment, Action::Decrement, Action::SetValue] {
                node.add_action(action);
            }
        } else {
            node.set_disabled();
        }
        push(id, node);
    }
    for (i, control) in controls().enumerate() {
        let id = NodeId(TOOLBAR + i as u64);
        if state.focus == Some(control) {
            focus = id;
        }
        push(id, button(control.label(state), control.enabled(state)));
    }
    if state.modal {
        let label = if state.help_open {
            "关闭快捷键说明"
        } else {
            "关闭对话框"
        };
        push(DIALOG_CLOSE, button(label, true));
        focus = DIALOG_CLOSE;
    } else {
        push(PLAYBACK_MENU, button("播放菜单", true));
    }
    for row in &state.accessible_rows {
        let id = NodeId(ROWS + row.index as u64);
        let mut node = Node::new(if state.help_open {
            Role::Label
        } else if state.playlist_open {
            Role::ListItem
        } else {
            Role::MenuItem
        });
        if state.help_open {
            node.set_value(row.label.as_str());
        } else {
            node.set_label(row.label.as_str());
            node.set_selected(row.selected);
            if row.enabled {
                node.add_action(Action::Click);
            } else {
                node.set_disabled();
            }
        }
        if row.focused {
            focus = id;
        }
        push(id, node);
    }
    nodes.push((ROOT, root));
    TreeUpdate {
        nodes,
        tree: Some(Tree::new(ROOT)),
        tree_id: TreeId::ROOT,
        focus,
    }
}

fn command(req: ActionRequest, state: &State, maximized: Option<bool>) -> Option<Command> {
    if req.target_tree != TreeId::ROOT {
        return None;
    }
    let id = req.target_node;
    if req.action == Action::Click {
        if id == DIALOG_CLOSE && state.modal {
            return Some(Command::Player(PlayerAction::Key("Escape".into())));
        }
        if id == PLAYBACK_MENU && !state.modal {
            return Some(Command::Player(PlayerAction::Menu));
        }
        if state.help_open {
            return None;
        }
        if id.0 >= ROWS {
            let index = usize::try_from(id.0 - ROWS).ok()?;
            let row = state
                .accessible_rows
                .iter()
                .find(|row| row.index == index)?;
            return row
                .enabled
                .then(|| Command::Player(PlayerAction::ActivateRow(index, row.label.clone())));
        }
        if id.0 >= TOOLBAR {
            let control = controls().nth(usize::try_from(id.0 - TOOLBAR).ok()?)?;
            return control
                .enabled(state)
                .then(|| Command::Player(control.into()));
        }
        maximized?;
        return BUTTONS
            .into_iter()
            .find(|&item| window_node(item) == id)
            .map(Command::Window);
    }
    let (current, max) = match id {
        POSITION if state.can_seek => (progress(state), 100.),
        VOLUME => (f64::from(state.volume), 150.),
        _ => return None,
    };
    let value = match (req.action, req.data) {
        (Action::Increment, _) => current + slider_step(id),
        (Action::Decrement, _) => current - slider_step(id),
        (Action::SetValue, Some(ActionData::NumericValue(v))) if v.is_finite() => v,
        _ => return None,
    }
    .clamp(0., max);
    Some(Command::Player(if id == VOLUME {
        PlayerAction::Volume(value.round() as u32)
    } else {
        PlayerAction::Seek(value / 100.)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(id: NodeId, action: Action) -> ActionRequest {
        ActionRequest {
            target_tree: TreeId::ROOT,
            target_node: id,
            action,
            data: None,
        }
    }

    #[test]
    fn reordering_buttons_preserves_the_action_of_existing_accessibility_nodes() {
        let mut state = State::default();
        let normal = tree(&state, Some(false));
        let close = normal.nodes[2].0;
        state.theme = "macos".into();
        let mac = tree(&state, Some(false));
        assert_eq!(mac.nodes[0].0, close);
        assert_eq!(mac.nodes[0].1.label(), Some("关闭"));
        assert!(matches!(
            command(request(close, Action::Click), &state, Some(false)),
            Some(Command::Window(Button::Close))
        ));
    }

    #[test]
    fn only_visible_enabled_buttons_accept_clicks() {
        let state = State::default();
        let window = tree(&state, Some(false));
        let full = tree(&state, None);
        assert_eq!(window.nodes.len(), full.nodes.len() + BUTTONS.len());
        for (id, node) in window.nodes {
            if node.role() != Role::Button {
                continue;
            }
            let click = || request(id, Action::Click);
            let action = command(click(), &state, Some(false));
            assert_eq!(action.is_some(), !node.is_disabled());
            if matches!(action, Some(Command::Window(_))) {
                assert!(command(click(), &state, None).is_none());
            }
        }
        assert!(command(request(NodeId(u64::MAX), Action::Click), &state, None).is_none());
    }

    #[test]
    fn slider_requests_validate_values_and_current_seekability() {
        let mut state = State::default();
        let set = |id, value| ActionRequest {
            data: Some(ActionData::NumericValue(value)),
            ..request(id, Action::SetValue)
        };
        assert!(command(set(POSITION, 60.), &state, None).is_none());
        state.can_seek = true;
        assert!(matches!(
            command(set(POSITION, 60.), &state, None),
            Some(Command::Player(PlayerAction::Seek(0.6)))
        ));
        assert!(matches!(
            command(set(VOLUME, 180.), &state, None),
            Some(Command::Player(PlayerAction::Volume(150)))
        ));
        state.volume = 100;
        assert!(matches!(
            command(request(VOLUME, Action::Increment), &state, None),
            Some(Command::Player(PlayerAction::Volume(105)))
        ));
        assert!(command(set(VOLUME, f64::NAN), &state, None).is_none());
        assert!(command(set(POSITION, f64::INFINITY), &state, None).is_none());
    }
}
