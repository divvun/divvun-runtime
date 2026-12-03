use crate::state::PlaygroundState;
use crate::syntax;
use divvun_runtime::{
    ast::Command,
    bundle::Bundle,
    modules::{
        PipelineEvent, PipelineValue,
        divvun::{GrammarErr, GrammarOutput},
    },
    ts::MODULES,
    util::fluent_loader::FluentLoader,
};
use fluent_bundle::FluentArgs;
use fluent_syntax::ast::{Expression, InlineExpression, PatternElement};
use futures_util::{FutureExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleInfo {
    pub id: String,
    pub path: String,
    pub name: String,
    pub pipeline_name: String,
    pub is_dev_path: bool,
    pub commands: HashMap<String, CommandInfo>,
    pub entry: EntryInfo,
    pub output: RefInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntryInfo {
    pub value_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefInfo {
    pub r#ref: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandInfo {
    pub module: String,
    pub command: String,
    pub returns: String,
    pub config_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineMetadata {
    pub name: String,
    pub is_default: bool,
    pub is_dev: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PipelineStepPayload {
    pub execution_id: String,
    pub step_index: usize,
    pub command_key: String,
    pub command: serde_json::Value,
    pub command_display: String,
    pub event_html: String,
    pub kind: Option<String>,
    pub value_type: Option<String>,
    pub event_rich_html: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FluentFileInfo {
    pub path: String,
    pub locale: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FluentMessageInfo {
    pub id: String,
    pub has_desc: bool,
    pub detected_params: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FluentMessageResult {
    pub title: String,
    pub description: String,
}

fn create_bundle_info(
    id: String,
    path: String,
    pipeline_name: String,
    is_dev_path: bool,
    bundle: &Bundle,
) -> BundleInfo {
    let defn = bundle.definition();
    let name = PathBuf::from(&path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Unknown")
        .to_string();

    let commands = defn
        .commands
        .iter()
        .map(|(k, v)| {
            // Look up config_name from CommandDef
            let config_name = MODULES
                .get(&v.module)
                .and_then(|commands| commands.get(&v.command))
                .and_then(|c| c.config.map(|s| s.to_string()));

            (
                k.clone(),
                CommandInfo {
                    module: v.module.clone(),
                    command: v.command.clone(),
                    returns: v.returns.clone(),
                    config_name,
                },
            )
        })
        .collect();

    BundleInfo {
        id,
        path,
        name,
        pipeline_name,
        is_dev_path,
        commands,
        entry: EntryInfo {
            value_type: defn.entry.value_type.as_str().to_string(),
        },
        output: RefInfo {
            r#ref: defn.output.r#ref.clone(),
        },
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TabInfo {
    pub tab_id: String,
    pub bundle_name: Option<String>,
    pub current_view: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowStateInfo {
    pub window_id: String,
    pub tabs: Vec<TabInfo>,
    pub active_tab_index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TabData {
    pub tab_id: String,
    pub bundle_info: Option<BundleInfo>,
    pub current_view: String,
    pub pipeline_input: String,
    pub fluent_file: Option<String>,
    pub fluent_message: Option<String>,
    pub fluent_args: HashMap<String, String>,
}

#[tauri::command]
pub async fn init_window(
    window_id: String,
    state: State<'_, PlaygroundState>,
) -> Result<WindowStateInfo, String> {
    tracing::info!("Initializing window: {}", window_id);

    let mut windows = state.windows.lock().await;

    let window_state = windows
        .entry(window_id.clone())
        .or_insert_with(|| crate::state::WindowState::new(window_id.clone()));

    let tabs_info: Vec<TabInfo> = window_state
        .tabs
        .iter()
        .map(|t| TabInfo {
            tab_id: t.tab_id.clone(),
            bundle_name: t.bundle_info.as_ref().map(|b| b.name.clone()),
            current_view: t.current_view.clone(),
        })
        .collect();

    Ok(WindowStateInfo {
        window_id: window_state.window_id.clone(),
        tabs: tabs_info,
        active_tab_index: window_state.active_tab_index,
    })
}

#[tauri::command]
pub async fn get_window_state(
    window_id: String,
    state: State<'_, PlaygroundState>,
) -> Result<WindowStateInfo, String> {
    tracing::info!("Getting window state: {}", window_id);

    let windows = state.windows.lock().await;
    let window_state = windows
        .get(&window_id)
        .ok_or_else(|| "Window not found".to_string())?;

    let tabs_info: Vec<TabInfo> = window_state
        .tabs
        .iter()
        .map(|t| TabInfo {
            tab_id: t.tab_id.clone(),
            bundle_name: t.bundle_info.as_ref().map(|b| b.name.clone()),
            current_view: t.current_view.clone(),
        })
        .collect();

    Ok(WindowStateInfo {
        window_id: window_state.window_id.clone(),
        tabs: tabs_info,
        active_tab_index: window_state.active_tab_index,
    })
}

#[tauri::command]
pub async fn create_tab(
    window_id: String,
    state: State<'_, PlaygroundState>,
) -> Result<TabInfo, String> {
    tracing::info!("Creating tab in window: {}", window_id);

    let mut windows = state.windows.lock().await;
    let window_state = windows
        .get_mut(&window_id)
        .ok_or_else(|| "Window not found".to_string())?;

    let new_tab = crate::state::TabState::new(uuid::Uuid::new_v4().to_string());
    let tab_info = TabInfo {
        tab_id: new_tab.tab_id.clone(),
        bundle_name: None,
        current_view: new_tab.current_view.clone(),
    };

    window_state.tabs.push(new_tab);
    window_state.active_tab_index = window_state.tabs.len() - 1;

    Ok(tab_info)
}

#[tauri::command]
pub async fn close_tab(
    window_id: String,
    tab_id: String,
    state: State<'_, PlaygroundState>,
) -> Result<(), String> {
    tracing::info!("Closing tab {} in window {}", tab_id, window_id);

    let mut windows = state.windows.lock().await;
    let window_state = windows
        .get_mut(&window_id)
        .ok_or_else(|| "Window not found".to_string())?;

    if window_state.tabs.len() <= 1 {
        return Err("Cannot close the last tab".to_string());
    }

    let tab_index = window_state
        .tabs
        .iter()
        .position(|t| t.tab_id == tab_id)
        .ok_or_else(|| "Tab not found".to_string())?;

    window_state.tabs.remove(tab_index);

    if window_state.active_tab_index >= window_state.tabs.len() {
        window_state.active_tab_index = window_state.tabs.len() - 1;
    }

    Ok(())
}

#[tauri::command]
pub async fn switch_tab(
    window_id: String,
    tab_index: usize,
    state: State<'_, PlaygroundState>,
) -> Result<(), String> {
    tracing::info!("Switching to tab {} in window {}", tab_index, window_id);

    let mut windows = state.windows.lock().await;
    let window_state = windows
        .get_mut(&window_id)
        .ok_or_else(|| "Window not found".to_string())?;

    if tab_index >= window_state.tabs.len() {
        return Err("Invalid tab index".to_string());
    }

    window_state.active_tab_index = tab_index;

    Ok(())
}

#[tauri::command]
pub async fn duplicate_tab(
    window_id: String,
    tab_id: String,
    state: State<'_, PlaygroundState>,
) -> Result<TabInfo, String> {
    tracing::info!("Duplicating tab {} in window {}", tab_id, window_id);

    let mut windows = state.windows.lock().await;
    let window_state = windows
        .get_mut(&window_id)
        .ok_or_else(|| "Window not found".to_string())?;

    let source_tab = window_state
        .get_tab_by_id(&tab_id)
        .ok_or_else(|| "Tab not found".to_string())?;

    let mut new_tab = source_tab.clone();
    new_tab.tab_id = uuid::Uuid::new_v4().to_string();
    new_tab.pipeline_steps.clear();

    let tab_info = TabInfo {
        tab_id: new_tab.tab_id.clone(),
        bundle_name: new_tab.bundle_info.as_ref().map(|b| b.name.clone()),
        current_view: new_tab.current_view.clone(),
    };

    window_state.tabs.push(new_tab);
    window_state.active_tab_index = window_state.tabs.len() - 1;

    Ok(tab_info)
}

#[tauri::command]
pub async fn get_tab_data(
    window_id: String,
    tab_id: String,
    state: State<'_, PlaygroundState>,
) -> Result<TabData, String> {
    tracing::info!(
        "Getting tab data for tab {} in window {}",
        tab_id,
        window_id
    );

    let windows = state.windows.lock().await;
    let window_state = windows
        .get(&window_id)
        .ok_or_else(|| "Window not found".to_string())?;

    let tab = window_state
        .get_tab_by_id(&tab_id)
        .ok_or_else(|| "Tab not found".to_string())?;

    Ok(TabData {
        tab_id: tab.tab_id.clone(),
        bundle_info: tab.bundle_info.clone(),
        current_view: tab.current_view.clone(),
        pipeline_input: tab.pipeline_input.clone(),
        fluent_file: tab.fluent_file.clone(),
        fluent_message: tab.fluent_message.clone(),
        fluent_args: tab.fluent_args.clone(),
    })
}

#[tauri::command]
pub async fn update_tab_input(
    window_id: String,
    tab_id: String,
    input: String,
    state: State<'_, PlaygroundState>,
) -> Result<(), String> {
    tracing::debug!("Updating input for tab {} in window {}", tab_id, window_id);

    let mut windows = state.windows.lock().await;
    let window_state = windows
        .get_mut(&window_id)
        .ok_or_else(|| "Window not found".to_string())?;

    let tab = window_state
        .get_tab_by_id_mut(&tab_id)
        .ok_or_else(|| "Tab not found".to_string())?;

    tab.pipeline_input = input;

    Ok(())
}

#[tauri::command]
pub async fn update_tab_view(
    window_id: String,
    tab_id: String,
    view: String,
    state: State<'_, PlaygroundState>,
) -> Result<(), String> {
    tracing::debug!(
        "Updating view for tab {} in window {} to {}",
        tab_id,
        window_id,
        view
    );

    let mut windows = state.windows.lock().await;
    let window_state = windows
        .get_mut(&window_id)
        .ok_or_else(|| "Window not found".to_string())?;

    let tab = window_state
        .get_tab_by_id_mut(&tab_id)
        .ok_or_else(|| "Tab not found".to_string())?;

    tab.current_view = view;

    Ok(())
}

// [spec:drt:req:playground.typescript]
#[tauri::command]
pub async fn load_bundle(
    window_id: String,
    tab_id: String,
    path: String,
    pipeline_name: Option<String>,
    state: State<'_, PlaygroundState>,
) -> Result<BundleInfo, String> {
    tracing::info!(
        "Loading bundle from: {} (pipeline: {:?}) for tab {} in window {}",
        path,
        pipeline_name,
        tab_id,
        window_id
    );

    let is_dev_path = path.ends_with(".ts");

    let bundle = if path.ends_with(".drb") {
        if let Some(ref name) = pipeline_name {
            Bundle::from_bundle_named(&path, name)
                .await
                .map_err(|e| format!("Failed to load bundle: {}", e))?
        } else {
            Bundle::from_bundle(&path)
                .await
                .map_err(|e| format!("Failed to load bundle: {}", e))?
        }
    } else {
        // A TypeScript pipeline's definition is built in memory, as `run`
        // builds it; a directory without pipeline.ts is an unpacked bundle.
        let load_path = PathBuf::from(&path);
        let typescript = {
            let load_path = load_path.clone();
            tokio::task::spawn_blocking(move || {
                divvun_runtime::ts::pipeline::definition(&load_path, true, &mut |_| {})
            })
            .await
            .map_err(|e| format!("Failed to prepare the TypeScript pipeline: {}", e))?
            .map_err(|e| format!("Failed to prepare the TypeScript pipeline: {}", e))?
        };

        match (typescript, &pipeline_name) {
            (Some((source, definition)), _) => {
                Bundle::from_definition(definition, &source, pipeline_name.as_deref())
                    .await
                    .map_err(|e| format!("Failed to load bundle: {}", e))?
            }
            (None, Some(name)) => Bundle::from_path_named(load_path, name)
                .await
                .map_err(|e| format!("Failed to load bundle: {}", e))?,
            (None, None) => Bundle::from_path(load_path)
                .await
                .map_err(|e| format!("Failed to load bundle: {}", e))?,
        }
    };

    let bundle_id = uuid::Uuid::new_v4().to_string();
    // If no pipeline name specified, use the actual default from the bundle
    let pipeline_name = pipeline_name.unwrap_or_else(|| bundle.bundle().default.clone());
    let bundle_info = create_bundle_info(
        bundle_id.clone(),
        path.clone(),
        pipeline_name.clone(),
        is_dev_path,
        &bundle,
    );

    let mut windows = state.windows.lock().await;
    let window_state = windows
        .get_mut(&window_id)
        .ok_or_else(|| "Window not found".to_string())?;

    let tab = window_state
        .get_tab_by_id_mut(&tab_id)
        .ok_or_else(|| "Tab not found".to_string())?;

    tab.bundle = Some(Arc::new(bundle));
    tab.bundle_info = Some(bundle_info.clone());
    tab.bundle_path = Some(path);
    tab.selected_pipeline = Some(pipeline_name);
    tab.pipeline_steps.clear();

    Ok(bundle_info)
}

#[tauri::command]
pub async fn list_pipelines(
    window_id: String,
    tab_id: String,
    state: State<'_, PlaygroundState>,
) -> Result<Vec<PipelineMetadata>, String> {
    tracing::debug!(
        "Listing pipelines for tab {} in window {}",
        tab_id,
        window_id
    );

    let windows = state.windows.lock().await;
    let window_state = windows
        .get(&window_id)
        .ok_or_else(|| "Window not found".to_string())?;

    let tab = window_state
        .get_tab_by_id(&tab_id)
        .ok_or_else(|| "Tab not found".to_string())?;

    let bundle = tab
        .bundle
        .as_ref()
        .ok_or_else(|| "No bundle loaded in tab".to_string())?;

    let pipeline_bundle = bundle.bundle();
    let default_pipeline = &pipeline_bundle.default;

    Ok(bundle
        .list_pipelines()
        .iter()
        .map(|name| {
            let is_default = name == default_pipeline;
            let is_dev = pipeline_bundle
                .pipelines
                .get(*name)
                .map(|p| p.dev)
                .unwrap_or(false);

            PipelineMetadata {
                name: name.to_string(),
                is_default,
                is_dev,
            }
        })
        .collect())
}

fn generate_rich_html(kind: &Option<String>, event: &PipelineEvent) -> Option<String> {
    match kind.as_deref() {
        Some("suggest") => {
            if let PipelineEvent::Value(PipelineValue::Json(val)) = event {
                let val: GrammarOutput = serde_json::from_value(val.clone()).ok()?;
                Some(generate_suggest_html(&val).unwrap())
            } else {
                None
            }
        }
        Some("audio") => {
            if let PipelineEvent::Value(PipelineValue::Bytes(bytes)) = event {
                generate_audio_html(bytes).ok()
            } else {
                None
            }
        }
        _ => None,
    }
}

fn generate_suggest_html(json: &GrammarOutput) -> Result<String, String> {
    let result = json;
    let mut html = String::from(r#"<div class="suggest-view">"#);

    // Sort errors by start position, keeping original index for data-error-index
    let mut sorted_errors: Vec<(usize, &GrammarErr)> = result.errors.iter().enumerate().collect();
    sorted_errors.sort_by_key(|(_, err)| err.start);

    // Generate text with inline error highlights
    html.push_str(r#"<div class="text-display">"#);
    let mut last_index = 0;
    for (original_idx, error) in sorted_errors.iter() {
        // Skip overlapping errors
        if error.start < last_index {
            continue;
        }

        // Text before error
        let before_text = &result.text[last_index..error.start];
        html.push_str(&html_escape::encode_text(before_text));

        // Error highlight
        html.push_str(&format!(
            r#"<span class="error-highlight" data-error-index="{}">{}</span>"#,
            original_idx,
            html_escape::encode_text(&error.form)
        ));

        last_index = error.end;
    }
    // Remaining text
    html.push_str(&html_escape::encode_text(&result.text[last_index..]));
    html.push_str(r#"</div>"#);

    // Generate error list
    if result.errors.is_empty() {
        html.push_str(r#"<div class="no-errors">✓ No errors found!</div>"#);
    } else {
        html.push_str(r#"<div class="error-list">"#);
        for (idx, error) in result.errors.iter().enumerate() {
            html.push_str(&format!(
                r#"<div class="error-item" data-error-index="{}">"#,
                idx
            ));
            html.push_str(r#"<div class="error-header">"#);
            html.push_str(&format!(
                r#"<span class="error-text">{}</span>"#,
                html_escape::encode_text(&error.form)
            ));
            html.push_str(&format!(
                r#"<span class="error-position">({}-{})</span>"#,
                error.start, error.end
            ));
            html.push_str(r#"</div>"#);

            html.push_str(&format!(
                r#"<div class="error-title">{}</div>"#,
                html_escape::encode_text(&error.title)
            ));

            html.push_str(&format!(
                r#"<div class="error-description">{}</div>"#,
                html_escape::encode_text(&error.description)
            ));

            if !error.suggestions.is_empty() {
                html.push_str(r#"<div class="suggestions">"#);
                for suggestion in &error.suggestions {
                    html.push_str(&format!(
                        r#"<span class="suggestion">{}</span>"#,
                        html_escape::encode_text(suggestion)
                    ));
                }
                html.push_str(r#"</div>"#);
            }
            html.push_str(r#"</div>"#);
        }
        html.push_str(r#"</div>"#);
    }

    html.push_str(r#"</div>"#);
    Ok(html)
}

fn generate_audio_html(bytes: &[u8]) -> Result<String, String> {
    let base64_data = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes);
    let byte_count = bytes.len();

    let html = format!(
        r#"<div class="audio-view">
  <div class="audio-info">
    <p>Audio file generated ({} bytes)</p>
  </div>
  <div class="audio-player-container">
    <audio controls src="data:audio/wav;base64,{}" preload="metadata">
      Your browser does not support the audio element.
    </audio>
  </div>
</div>"#,
        byte_count.to_string().as_str(),
        base64_data
    );

    Ok(html)
}

fn determine_kind(cmd: &Command, event: &PipelineEvent) -> Option<String> {
    // First, check if command explicitly specifies a kind (from CommandDef or ast.json)
    if let Some(ref kind) = cmd.kind {
        return Some(kind.clone());
    }

    // Fall back to content-based detection for JSON
    if let PipelineEvent::Value(PipelineValue::Json(_)) = event {
        return Some("json".to_string());
    }

    // Default to plain text
    None
}

#[tauri::command]
pub async fn run_pipeline(
    window_id: String,
    tab_id: String,
    input: String,
    app_handle: AppHandle,
    state: State<'_, PlaygroundState>,
) -> Result<String, String> {
    tracing::info!(
        "Running pipeline for tab {} in window {}",
        tab_id,
        window_id
    );

    let windows = state.windows.lock().await;
    let window_state = windows
        .get(&window_id)
        .ok_or_else(|| "Window not found".to_string())?;

    let tab = window_state
        .get_tab_by_id(&tab_id)
        .ok_or_else(|| "Tab not found".to_string())?;

    let bundle = tab
        .bundle
        .as_ref()
        .ok_or_else(|| "No bundle loaded in tab".to_string())?;

    let execution_id = uuid::Uuid::new_v4().to_string();
    let execution_id_clone = execution_id.clone();
    let app_handle_clone = app_handle.clone();
    let window_id_clone = window_id.clone();
    let tab_id_clone = tab_id.clone();

    // Create tap function to emit events
    let tap = Arc::new(move |key: &str, cmd: &Command, event: &PipelineEvent| {
        let execution_id = execution_id_clone.clone();
        let app_handle = app_handle_clone.clone();
        let window_id = window_id_clone.clone();
        let tab_id = tab_id_clone.clone();
        let command_key = key.to_string();
        let command_json = serde_json::to_value(cmd).unwrap_or_default();
        let kind = determine_kind(cmd, event);
        let value_type = cmd.returns.clone();

        // Format the event output - pretty-print JSON based on data type
        let event_str = match event {
            PipelineEvent::Value(PipelineValue::Json(val)) => {
                // Always pretty-print JSON data, regardless of kind
                serde_json::to_string_pretty(val).unwrap_or_else(|_| format!("{:#}", event))
            }
            _ => format!("{:#}", event),
        };

        // Convert to HTML with syntax highlighting
        let event_html = if let Some(ref syntax_kind) = kind {
            syntax::highlight_to_html(&event_str, syntax_kind)
        } else {
            html_escape::encode_text(&event_str).to_string()
        };

        // Generate rich HTML for interactive views
        let event_rich_html = generate_rich_html(&kind, event);

        let command_display = cmd.as_str(None);

        async move {
            // Emit event to frontend with window and tab context
            #[derive(Serialize, Clone)]
            struct PipelineStepEvent {
                window_id: String,
                tab_id: String,
                execution_id: String,
                step_index: usize,
                command_key: String,
                command: serde_json::Value,
                command_display: String,
                event_html: String,
                kind: Option<String>,
                value_type: Option<String>,
                event_rich_html: Option<String>,
            }

            let payload = PipelineStepEvent {
                window_id,
                tab_id,
                execution_id: execution_id.clone(),
                step_index: 0, // We'll increment this in the frontend
                command_key,
                command: command_json,
                command_display,
                event_html,
                kind,
                value_type: Some(value_type),
                event_rich_html,
            };

            if let Err(e) = app_handle.emit("pipeline-step", payload) {
                tracing::error!("Failed to emit pipeline-step event: {}", e);
            }

            divvun_runtime::modules::TapOutput::Continue
        }
        .boxed()
    });

    // Create pipeline with tap
    let pipe = bundle
        .create_with_tap(serde_json::json!({}), tap)
        .await
        .map_err(|e| format!("Failed to create pipeline: {}", e))?;

    // Run pipeline
    let mut stream = pipe.forward(PipelineValue::String(input)).await;
    let mut final_output = String::new();

    while let Some(result) = stream.next().await {
        match result {
            Ok(output) => {
                final_output = format!("{:#}", output);
            }
            Err(e) => {
                return Err(format!("Pipeline error: {}", e));
            }
        }
    }

    Ok(final_output)
}

#[tauri::command]
pub async fn list_ftl_files(
    window_id: String,
    tab_id: String,
    state: State<'_, PlaygroundState>,
) -> Result<Vec<FluentFileInfo>, String> {
    tracing::info!(
        "Listing .ftl files for tab {} in window {}",
        tab_id,
        window_id
    );

    let windows = state.windows.lock().await;
    let window_state = windows
        .get(&window_id)
        .ok_or_else(|| "Window not found".to_string())?;

    let tab = window_state
        .get_tab_by_id(&tab_id)
        .ok_or_else(|| "Tab not found".to_string())?;

    let bundle = tab
        .bundle
        .as_ref()
        .ok_or_else(|| "No bundle loaded in tab".to_string())?;

    let context = bundle.context();
    let files = context
        .load_files_glob("*.ftl")
        .await
        .map_err(|e| format!("Failed to load .ftl files: {}", e))?;

    let mut ftl_files = Vec::new();
    for (path, _) in files {
        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| "Invalid filename".to_string())?;

        // Extract locale from filename like "errors-en.ftl" -> "en"
        let locale = if let Some(stem) = filename.strip_suffix(".ftl") {
            if let Some(dash_pos) = stem.rfind('-') {
                stem[dash_pos + 1..].to_string()
            } else {
                "unknown".to_string()
            }
        } else {
            "unknown".to_string()
        };

        ftl_files.push(FluentFileInfo {
            path: filename.to_string(),
            locale,
        });
    }

    Ok(ftl_files)
}

/// Recursively extract all variable references from a Fluent pattern
fn extract_variables_from_pattern<S>(pattern: &fluent_syntax::ast::Pattern<S>) -> HashSet<String>
where
    S: AsRef<str>,
{
    let mut variables = HashSet::new();

    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            extract_variables_from_expression(expression, &mut variables);
        }
    }

    variables
}

/// Recursively extract variable references from an expression
fn extract_variables_from_expression<S>(expression: &Expression<S>, variables: &mut HashSet<String>)
where
    S: AsRef<str>,
{
    match expression {
        Expression::Inline(inline) => {
            extract_variables_from_inline(inline, variables);
        }
        Expression::Select { selector, variants } => {
            extract_variables_from_inline(selector, variables);
            for variant in variants {
                for element in &variant.value.elements {
                    if let PatternElement::Placeable { expression } = element {
                        extract_variables_from_expression(expression, variables);
                    }
                }
            }
        }
    }
}

/// Extract variable references from an inline expression
fn extract_variables_from_inline<S>(inline: &InlineExpression<S>, variables: &mut HashSet<String>)
where
    S: AsRef<str>,
{
    match inline {
        InlineExpression::VariableReference { id } => {
            variables.insert(id.name.as_ref().to_string());
        }
        InlineExpression::FunctionReference { arguments, .. } => {
            // Check positional arguments
            for arg in &arguments.positional {
                extract_variables_from_inline(arg, variables);
            }
            // Check named arguments
            for arg in &arguments.named {
                extract_variables_from_inline(&arg.value, variables);
            }
        }
        InlineExpression::MessageReference { attribute, .. } => {
            // Message references don't contain variables themselves
            if let Some(_attr) = attribute {
                // Attributes don't contain variables in their identifiers
            }
        }
        InlineExpression::TermReference {
            attribute,
            arguments,
            ..
        } => {
            if let Some(_attr) = attribute {
                // Attributes don't contain variables
            }
            if let Some(args) = arguments {
                for arg in &args.positional {
                    extract_variables_from_inline(arg, variables);
                }
                for arg in &args.named {
                    extract_variables_from_inline(&arg.value, variables);
                }
            }
        }
        InlineExpression::Placeable { expression } => {
            extract_variables_from_expression(expression, variables);
        }
        InlineExpression::StringLiteral { .. } | InlineExpression::NumberLiteral { .. } => {
            // Literals don't contain variables
        }
    }
}

#[tauri::command]
pub async fn get_ftl_messages(
    window_id: String,
    tab_id: String,
    file_path: String,
    state: State<'_, PlaygroundState>,
) -> Result<Vec<FluentMessageInfo>, String> {
    tracing::info!(
        "Getting messages from .ftl file: {} for tab {} in window {}",
        file_path,
        tab_id,
        window_id
    );

    let windows = state.windows.lock().await;
    let window_state = windows
        .get(&window_id)
        .ok_or_else(|| "Window not found".to_string())?;

    let tab = window_state
        .get_tab_by_id(&tab_id)
        .ok_or_else(|| "Tab not found".to_string())?;

    let bundle = tab
        .bundle
        .as_ref()
        .ok_or_else(|| "No bundle loaded in tab".to_string())?;

    let context = bundle.context();
    let bytes = context
        .load_file(&file_path)
        .await
        .map_err(|e| format!("Failed to load file {}: {}", file_path, e))?;

    let content = String::from_utf8(bytes)
        .map_err(|e| format!("Failed to read file {}: {}", file_path, e))?;

    // Parse the Fluent resource
    let resource = fluent::FluentResource::try_new(content)
        .map_err(|e| format!("Failed to parse Fluent file: {:?}", e.1))?;

    let mut messages = Vec::new();
    for entry in resource.entries() {
        if let fluent_syntax::ast::Entry::Message(msg) = entry {
            let id = msg.id.name.to_string();
            let has_desc = msg.attributes.iter().any(|attr| attr.id.name == "desc");

            // Properly extract variable references from the AST
            let mut detected_params = HashSet::new();

            // Extract from message value
            if let Some(ref pattern) = msg.value {
                detected_params.extend(extract_variables_from_pattern(pattern));
            }

            // Extract from description attribute
            if let Some(desc_attr) = msg.attributes.iter().find(|attr| attr.id.name == "desc") {
                detected_params.extend(extract_variables_from_pattern(&desc_attr.value));
            }

            let mut params: Vec<String> = detected_params.into_iter().collect();
            params.sort();

            messages.push(FluentMessageInfo {
                id,
                has_desc,
                detected_params: params,
            });
        }
    }

    Ok(messages)
}

#[tauri::command]
pub async fn test_ftl_message(
    window_id: String,
    tab_id: String,
    locale: String,
    message_id: String,
    args: HashMap<String, String>,
    state: State<'_, PlaygroundState>,
) -> Result<FluentMessageResult, String> {
    tracing::info!(
        "Testing message {} with locale {} for tab {} in window {}",
        message_id,
        locale,
        tab_id,
        window_id
    );

    let windows = state.windows.lock().await;
    let window_state = windows
        .get(&window_id)
        .ok_or_else(|| "Window not found".to_string())?;

    let tab = window_state
        .get_tab_by_id(&tab_id)
        .ok_or_else(|| "Tab not found".to_string())?;

    let bundle = tab
        .bundle
        .as_ref()
        .ok_or_else(|| "No bundle loaded in tab".to_string())?;

    let context = bundle.context();

    // Load the FluentLoader
    let fluent_loader = FluentLoader::new(context.clone(), "*.ftl", &locale)
        .await
        .map_err(|e| format!("Failed to create FluentLoader: {}", e))?;

    // Convert args to FluentArgs
    let mut fluent_args = FluentArgs::new();
    for (key, value) in &args {
        tracing::debug!("Setting fluent arg: {} = {}", key, value);
        fluent_args.set(key, value);
    }

    tracing::debug!(
        "Calling get_message with locale={}, message_id={}, args={:?}",
        locale,
        message_id,
        args
    );

    // Get the message
    let (title, description) = fluent_loader
        .get_message(Some(&locale), &message_id, Some(&fluent_args))
        .map_err(|e| format!("Failed to get message: {}", e))?;

    tracing::debug!("Got result: title={}, desc={}", title, description);

    Ok(FluentMessageResult { title, description })
}

#[tauri::command]
pub async fn get_cli_args(cli_args: State<'_, crate::CliArgs>) -> Result<Option<String>, String> {
    Ok(cli_args
        .initial_path
        .as_ref()
        .map(|p| p.to_string_lossy().to_string()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigFieldInfo {
    pub name: String,
    pub doc: Vec<String>,
    pub type_name: String,
}

#[tauri::command]
pub fn get_command_config_fields(
    module: String,
    command: String,
) -> Result<Option<Vec<ConfigFieldInfo>>, String> {
    tracing::info!("Getting config fields for command {}::{}", module, command);

    if let Some(commands) = MODULES.get(&module) {
        if let Some(cmd_def) = commands.get(&command) {
            if let Some(config_shape) = cmd_def.config_shape {
                let fields = if let facet::Type::User(facet::UserType::Struct(struct_type)) =
                    config_shape.ty
                {
                    struct_type
                        .fields
                        .iter()
                        .map(|field| ConfigFieldInfo {
                            name: field.name.to_string(),
                            doc: field.doc.iter().map(|s| s.to_string()).collect(),
                            type_name: format!("{:?}", field.shape().ty),
                        })
                        .collect()
                } else {
                    Vec::new()
                };

                return Ok(Some(fields));
            } else {
                return Ok(None);
            }
        }
    }

    Err(format!("Command {}::{} not found", module, command))
}
