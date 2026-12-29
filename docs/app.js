const FLOWRUST_EXAMPLES = {
  modern: {
    fr: `@table("notes")
entity Note {
    @primary_key
    id: long
    title: string
    summary: string?
}

@group("/api/v1/notes")
mod notes_routes {
    @get("/")
    async fn list_notes(state: AppState): ApiResult[List[NoteResponseDto]] {
        let rows = Note.list_all(state.db).await?
        return ok(rows.select(|n| to_note_response(n)))
    }

    @get("/{id}")
    async fn get_note(state: AppState, id: Path[long]): ApiResult[NoteResponseDto] {
        let note = Note.get_or_404(state.db, id).await?
        return ok(to_note_response(note))
    }

    @post("/")
    async fn create_note(state: AppState, dto: Validated[CreateNoteDto]): ApiCreated[NoteResponseDto] {
        let model = NoteActiveModel {
            title: dto.title,
            summary: dto.summary ?? "Sin resumen",
        }
        let saved = model.insert(state.db).await?
        return created(to_note_response(saved))
    }

    @delete("/{id}")
    async fn delete_note(state: AppState, id: Path[long]): Result[StatusCode, ApiError] {
        Note.delete_id(state.db, id).await?
        return no_content()
    }
}`,
    rs: `// Retorno ':', tipos 'string?', operador '??', '.select(...)' estilo LINQ y CRUD directo:
pub async fn list_notes(State(ref state): State<AppState>) -> ApiResult<Vec<NoteResponseDto>> {
    let rows = Note::list_all(state.db.as_ref()).await?;
    return ok(rows.select(|n| to_note_response(n)));
}

pub async fn get_note(
    State(ref state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<NoteResponseDto> {
    let note = Note::get_or_404(state.db.as_ref(), id).await?;
    return ok(to_note_response(note));
}

pub async fn create_note(
    State(ref state): State<AppState>,
    ValidatedJson(dto): ValidatedJson<CreateNoteDto>,
) -> ApiCreated<NoteResponseDto> {
    let model = NoteActiveModel {
        title: Set(dto.title),
        summary: Set((dto.summary).unwrap_or_else(|| "Sin resumen".to_string())),
        ..Default::default()
    };
    let saved = model.insert(state.db.as_ref()).await?;
    return created(to_note_response(saved));
}

pub async fn delete_note(
    State(ref state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    Note::delete_id(state.db.as_ref(), id).await?;
    return no_content();
}`
  },
  crates: {
    fr: `# En flowrust.toml:
# [dependencies]
# reqwest = { version = "0.12", features = ["json"] }
# chrono = { version = "0.4", features = ["serde"] }

use reqwest.Client
use chrono.Utc

async fn ping_externo(): Result[string, ApiError] {
    let now = Utc.now().to_rfc3339()
    let _client = Client.new()
    return Ok(f"Sincronizado en {now}")
}`,
    rs: `// flowrust-cli inyecta [dependencies] en .flowrust/generated/Cargo.toml
use reqwest::Client;
use chrono::Utc;

pub async fn ping_externo() -> Result<String, ApiError> {
    let now = Utc::now().to_rfc3339();
    let _client = Client::new();
    return Ok(format!("Sincronizado en {}", now));
}`
  },
  cloud: {
    fr: `# En flowrust.toml:
# jobs_backend = "database"
# realtime_backend = "redis"

@group("/api/v1/events")
mod events_routes {
    @post("/notify")
    async fn notify(state: AppState): Result[StatusCode, ApiError] {
        let _job = state.jobs.enqueue("send_email", "{\"to\":\"a@b.com\"}", 3).await?
        let msg = RealtimeMessage {
            room: "notes:1",
            sender: "api",
            payload: "updated",
        }
        let _ = state.realtime.publish_async(msg).await?
        return Ok(StatusCode.ACCEPTED)
    }
}`,
    rs: `// AppState generado automáticamente con DatabaseJobStore + RedisRealtimeBackend:
#[derive(Clone)]
pub struct AppState {
    pub db: Arc<DatabaseConnection>,
    pub mediator: Arc<Mediator>,
    pub jwt: JwtConfig,
    pub jobs: DatabaseJobStore,
    pub realtime: RealtimeHub,
}

pub async fn notify(State(ref state): State<AppState>) -> Result<StatusCode, ApiError> {
    let _job = state.jobs.enqueue("send_email", "{\"to\":\"a@b.com\"}", 3).await?;
    let msg = RealtimeMessage {
        room: "notes:1".to_string(),
        sender: "api".to_string(),
        payload: "updated".to_string(),
    };
    let _ = state.realtime.publish_async(msg).await?;
    return Ok(StatusCode::ACCEPTED);
}`
  },
  entity: {
    fr: `@table("users")
entity User {
    @primary_key
    id: long
    @unique
    email: string
    @has_many(entity = "Task")
    tasks: List[Task]
}

@table("tasks")
entity Task {
    @primary_key
    id: long
    title: string
    created_at: DateTime
    owner_id: long
    @belongs_to(entity = "User", from = "owner_id", to = "id")
    owner: Option[User]
}`,
    rs: `pub mod task {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "tasks")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub title: String,
        pub created_at: DateTime<Utc>,
        pub owner_id: i64,
    }

    impl Entity {
        pub async fn get_or_404(db: &DatabaseConnection, id: i64) -> Result<Model, ApiError> {
            Self::find_by_id(id).one(db).await?
                .ok_or_else(|| ApiError::not_found("Task not found"))
        }
    }
}`
  },
  validation: {
    fr: `struct CreateTaskDto {
    @min_len(3)
    @max_len(120)
    title: string
}

impl CreateTaskDto {
    fn validate(ref self): Result[(), ApiError] {
        if self.title.trim() == "reserved" {
            return Err(ApiError.validation("title", "Title cannot be 'reserved'"))
        }
        return Ok(())
    }
}`,
    rs: `#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateTaskDto {
    pub title: String,
}

impl Validatable for CreateTaskDto {
    fn validate(&self) -> Result<(), ApiError> {
        if self.title.trim().chars().count() < 3 {
            return Err(ApiError::validation("title", "Must be at least 3 characters"));
        }
        if self.title.trim().chars().count() > 120 {
            return Err(ApiError::validation("title", "Must be at most 120 characters"));
        }
        if self.title.trim() == "reserved" {
            return Err(ApiError::validation("title", "Title cannot be 'reserved'"));
        }
        Ok(())
    }
}`
  },
  mediator: {
    fr: `struct CreateTaskCmd {
    title: string
    owner_id: long
}

impl Command for CreateTaskCmd {
    type Response = TaskResponseDto
}

struct CreateTaskHandler {
    db: DbContext
}

impl CommandHandler[CreateTaskCmd] for CreateTaskHandler {
    async fn handle(ref self, cmd: CreateTaskCmd): Result[TaskResponseDto, ApiError] {
        let active = TaskActiveModel {
            title: cmd.title,
            completed: false,
            owner_id: cmd.owner_id,
        }
        let saved = active.insert(self.db).await?
        return Ok(TaskResponseDto { id: saved.id, title: saved.title, completed: saved.completed, owner_id: saved.owner_id })
    }
}`,
    rs: `#[async_trait]
impl CommandHandler<CreateTaskCmd> for CreateTaskHandler {
    async fn handle(&self, cmd: CreateTaskCmd) -> Result<TaskResponseDto, ApiError> {
        let active = TaskActiveModel {
            title: Set(cmd.title),
            completed: Set(false),
            owner_id: Set(cmd.owner_id),
            ..Default.default()
        };
        let saved = active.insert(self.db.as_ref()).await?;
        Ok(TaskResponseDto {
            id: saved.id,
            title: saved.title,
            completed: saved.completed,
            owner_id: saved.owner_id,
        })
    }
}`
  },
  security: {
    fr: `@group("/api/v1/tasks")
mod tasks_routes {
    @delete("/{id}")
    @require_role("admin", "member")
    async fn delete_task(
        auth: AuthUser,
        state: AppState,
        id: Path[long]
    ): Result[StatusCode, ApiError] {
        let _task = Task.get_or_404(state.db, id).await?
        Task.delete_by_id(id).exec(state.db).await?
        return no_content()
    }
}`,
    rs: `pub mod tasks_routes {
    use super::*;

    pub async fn delete_task(
        auth: AuthUser,
        State(ref state): State<AppState>,
        Path(id): Path<i64>,
    ) -> Result<StatusCode, ApiError> {
        require_any_role(&auth, &["admin", "member"])?;
        let _task = Task::get_or_404(state.db.as_ref(), id).await?;
        Task::delete_by_id(id).exec(state.db.as_ref()).await?;
        no_content()
    }

    pub fn router() -> Router<AppState> {
        Router::new().route("/{id}", delete(delete_task))
    }
}`
  },
  enum_match: {
    fr: `import "dtos/task_dto.fr"

enum TaskPriority {
    Low,
    Medium,
    High,
}

fn priority_label(p: TaskPriority): string {
    let labels = ["baja", "media", "alta"]
    match p {
        TaskPriority.Low => return labels[0]
        TaskPriority.Medium => return labels[1]
        TaskPriority.High => return labels[2]
    }
}`,
    rs: `#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskPriority {
    Low,
    Medium,
    High,
}

fn priority_label(p: TaskPriority) -> String {
    let labels = vec!["baja", "media", "alta"];
    match p {
        TaskPriority::Low => return labels[0],
        TaskPriority::Medium => return labels[1],
        TaskPriority::High => return labels[2],
    }
}`
  },
  fluent: {
    fr: `struct CreateNoteDto {
    @min_len(3)
    @max_len(120)
    title: string
    @not_empty
    content: string
}

validator CreateNoteValidator for CreateNoteDto {
    rule_for(title)
        .not_empty()
        .min_len(3)
        .max_len(120)
        .with_message("El título debe tener entre 3 y 120 caracteres")

    rule_for(content)
        .not_empty()
        .must(|c| not c.contains("spam"), "Sin spam")
}`,
    rs: `pub struct CreateNoteValidator;

impl Validatable for CreateNoteDto {
    fn validate(&self) -> Result<(), ApiError> {
        let mut __validator = FluentValidator::new();
        __validator.rule_for("title", &self.title)
            .not_empty()
            .min_len(3)
            .max_len(120)
            .with_message("El título debe tener entre 3 y 120 caracteres");
        __validator.rule_for("content", &self.content)
            .not_empty()
            .must(|c| !(c.contains("spam")), "Sin spam");
        __validator.finish()
    }
}`
  }
};

function escapeHtml(str) {
  return str
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
}

const KEYWORDS = new Set([
  'entity', 'struct', 'enum', 'interface', 'impl', 'mod', 'import', 'use', 'test', 'validator',
  'rule_for', 'when', 'unless', 'fn', 'async', 'await', 'let', 'mut', 'ref', 'return',
  'if', 'else', 'for', 'in', 'while', 'and', 'or', 'not', 'true', 'false', 'type', 'pub', 'match', 'self'
]);

const PRIMITIVE_TYPES = new Set([
  'int', 'long', 'byte', 'float', 'double', 'decimal', 'number', 'str', 'string', 'bool', 'void',
  'list', 'List', 'Array', 'map', 'Map', 'Dict', 'Dictionary', 'DateTime', 'Guid', 'Uuid',
  'i64', 'i32', 'u64', 'u8', 'f64', 'usize', 'String', 'Vec', 'HashMap',
  'Option', 'Result', 'ApiResult', 'ApiCreated', 'Validated', 'DatabaseJobStore', 'RealtimeHub', 'RealtimeMessage',
  'Arc', 'Ok', 'Err', 'Some', 'None',
  'Set', 'Default'
]);

/**
 * Tokenizador seguro de sintaxis para FlowRust, Rust, JSON y CLI.
 */
function highlightCode(code, lang = '') {
  const lowerLang = (lang || '').toLowerCase();
  let i = 0;
  let out = '';
  const n = code.length;

  while (i < n) {
    const ch = code[i];

    // Comentarios // o # (en FlowRust y CLI)
    if ((ch === '/' && code[i + 1] === '/') || (ch === '#' && code[i + 1] !== '[' && code[i + 1] !== '!')) {
      let j = i;
      while (j < n && code[j] !== '\n') j++;
      out += `<span class="tok-comment">${escapeHtml(code.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // Atributos Rust #[...] o #![...]
    if (ch === '#' && (code[i + 1] === '[' || code[i + 1] === '!')) {
      let j = i;
      while (j < n && code[j] !== '\n') j++;
      out += `<span class="tok-attr">${escapeHtml(code.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // Atributos FlowRust @...
    if (ch === '@') {
      let j = i + 1;
      while (j < n && /[a-zA-Z0-9_]/.test(code[j])) j++;
      out += `<span class="tok-attr">${escapeHtml(code.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // f-strings f"..." o cadenas normales "..."
    if ((ch === 'f' && code[i + 1] === '"') || ch === '"') {
      let j = ch === 'f' ? i + 2 : i + 1;
      while (j < n) {
        if (code[j] === '\\') {
          j += 2;
          continue;
        }
        if (code[j] === '"') {
          j++;
          break;
        }
        j++;
      }
      out += `<span class="tok-str">${escapeHtml(code.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // Números
    if (/[0-9]/.test(ch) && (i === 0 || !/[a-zA-Z0-9_]/.test(code[i - 1]))) {
      let j = i;
      while (j < n && /[0-9._]/.test(code[j])) j++;
      out += `<span class="tok-num">${escapeHtml(code.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // Identificadores, palabras clave, macros y tipos
    if (/[a-zA-Z_]/.test(ch)) {
      let j = i + 1;
      while (j < n && /[a-zA-Z0-9_]/.test(code[j])) j++;
      const word = code.slice(i, j);

      if (code[j] === '!' && lowerLang !== 'json') {
        out += `<span class="tok-attr">${escapeHtml(word + '!')}</span>`;
        i = j + 1;
        continue;
      }

      if (KEYWORDS.has(word)) {
        out += `<span class="tok-kw">${escapeHtml(word)}</span>`;
      } else if (PRIMITIVE_TYPES.has(word) || /^[A-Z][a-zA-Z0-9_]*$/.test(word)) {
        out += `<span class="tok-type">${escapeHtml(word)}</span>`;
      } else {
        out += escapeHtml(word);
      }
      i = j;
      continue;
    }

    // Operadores llamativos (->, ::, =>)
    if ((ch === '-' && code[i + 1] === '>') || (ch === ':' && code[i + 1] === ':') || (ch === '=' && code[i + 1] === '>')) {
      out += `<span class="tok-op">${escapeHtml(code.slice(i, i + 2))}</span>`;
      i += 2;
      continue;
    }

    out += escapeHtml(ch);
    i++;
  }

  return out;
}

function attachCopyHandler(btn, getText) {
  if (!btn) return;
  btn.addEventListener('click', async () => {
    try {
      await navigator.clipboard.writeText(getText());
      const prev = btn.textContent;
      btn.textContent = 'Copiado ✓';
      btn.classList.add('copied');
      setTimeout(() => {
        btn.textContent = prev;
        btn.classList.remove('copied');
      }, 1400);
    } catch {
      btn.textContent = 'Error';
    }
  });
}

function initLandingComparator() {
  const frCode = document.getElementById('code-fr');
  const rsCode = document.getElementById('code-rs');
  const cliCode = document.getElementById('code-cli');
  const buttons = document.querySelectorAll('.tab-btn');

  if (cliCode) {
    const rawCli = cliCode.textContent.trim();
    cliCode.innerHTML = highlightCode(rawCli, 'cli');
    attachCopyHandler(document.getElementById('copy-cli'), () => rawCli);
  }

  if (!frCode || !rsCode || !buttons.length) return;

  let currentFr = '';
  let currentRs = '';

  function selectTab(key) {
    const ex = FLOWRUST_EXAMPLES[key];
    if (!ex) return;
    currentFr = ex.fr;
    currentRs = ex.rs;
    frCode.innerHTML = highlightCode(ex.fr, 'flowrust');
    rsCode.innerHTML = highlightCode(ex.rs, 'rust');
    buttons.forEach(b => b.classList.toggle('active', b.dataset.tab === key));
  }

  attachCopyHandler(document.getElementById('copy-fr'), () => currentFr);
  attachCopyHandler(document.getElementById('copy-rs'), () => currentRs);

  buttons.forEach(btn => {
    btn.addEventListener('click', () => selectTab(btn.dataset.tab));
  });
  selectTab('modern');
}

function inlineFormat(text) {
  let out = escapeHtml(text);
  out = out.replace(/`([^`]+)`/g, '<code>$1</code>');
  out = out.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
  out = out.replace(/\[([^\]]+)\]\(([^)]+)\)/g, '<a href="$2">$1</a>');
  return out;
}

function renderMarkdown(md) {
  const lines = md.replace(/\r\n/g, '\n').split('\n');
  let html = '';
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    if (line.startsWith('```')) {
      const lang = line.slice(3).trim() || 'text';
      i++;
      const codeLines = [];
      while (i < lines.length && !lines[i].startsWith('```')) {
        codeLines.push(lines[i]);
        i++;
      }
      i++;
      const rawCode = codeLines.join('\n');
      const highlighted = highlightCode(rawCode, lang);
      html += `<div class="doc-code-wrap"><div class="doc-code-bar"><span>${escapeHtml(lang)}</span><button class="copy-btn doc-copy-btn" type="button">Copiar</button></div><pre><code class="lang-${escapeHtml(lang)}">${highlighted}</code></pre></div>`;
      continue;
    }

    if (line.startsWith('|') && i + 1 < lines.length && /^\|\s*:?-{3,}/.test(lines[i + 1].trim())) {
      const headers = line.split('|').slice(1, -1).map(s => s.trim());
      i += 2;
      html += '<div class="table-wrap"><table><thead><tr>' + headers.map(h => `<th>${inlineFormat(h)}</th>`).join('') + '</tr></thead><tbody>';
      while (i < lines.length && lines[i].startsWith('|')) {
        const cols = lines[i].split('|').slice(1, -1).map(s => s.trim());
        html += '<tr>' + cols.map(c => `<td>${inlineFormat(c)}</td>`).join('') + '</tr>';
        i++;
      }
      html += '</tbody></table></div>';
      continue;
    }

    if (line.startsWith('# ')) {
      html += `<h1>${inlineFormat(line.slice(2))}</h1>`;
    } else if (line.startsWith('## ')) {
      html += `<h2>${inlineFormat(line.slice(3))}</h2>`;
    } else if (line.startsWith('### ')) {
      html += `<h3>${inlineFormat(line.slice(4))}</h3>`;
    } else if (line.startsWith('> ')) {
      html += `<blockquote>${inlineFormat(line.slice(2))}</blockquote>`;
    } else if (line.trim() === '---') {
      html += '<hr style="border:0;border-top:1px solid var(--border);margin:20px 0;">';
    } else if (/^\s*-\s+\[x\]\s+/.test(line)) {
      html += `<div><span class="check-done">✓</span>${inlineFormat(line.replace(/^\s*-\s+\[x\]\s+/, ''))}</div>`;
    } else if (/^\s*-\s+\[ \]\s+/.test(line)) {
      html += `<div><span class="check-todo">○</span>${inlineFormat(line.replace(/^\s*-\s+\[ \]\s+/, ''))}</div>`;
    } else if (/^\s*[-*]\s+/.test(line) || /^\s*\d+\.\s+/.test(line)) {
      html += `<div style="padding-left:14px;">• ${inlineFormat(line.replace(/^\s*(?:[-*]|\d+\.)\s+/, ''))}</div>`;
    } else if (line.trim() === '') {
      html += '<div style="height:8px;"></div>';
    } else {
      html += `<p>${inlineFormat(line)}</p>`;
    }
    i++;
  }
  return html;
}

function initMobileNav() {
  const toggle = document.getElementById('nav-toggle');
  const links = document.getElementById('nav-links');
  if (!toggle || !links) return;
  toggle.addEventListener('click', () => {
    const open = links.classList.toggle('open');
    toggle.setAttribute('aria-expanded', String(open));
  });
  links.querySelectorAll('a').forEach(a => {
    a.addEventListener('click', () => {
      links.classList.remove('open');
      toggle.setAttribute('aria-expanded', 'false');
    });
  });
}

function initDocsPortal() {
  const nav = document.getElementById('docs-nav');
  const view = document.getElementById('docs-view');
  const searchInput = document.getElementById('docs-search');
  const countEl = document.getElementById('docs-count');
  const pagerEl = document.getElementById('docs-pager');
  const sidebar = document.getElementById('docs-sidebar');
  const sidebarToggle = document.getElementById('sidebar-toggle');
  const backdrop = document.getElementById('docs-backdrop');
  if (!nav || !view || !Array.isArray(window.FLOWRUST_SPECS)) return;

  const specs = window.FLOWRUST_SPECS;
  if (countEl) countEl.textContent = String(specs.length);

  function closeDrawer() {
    if (sidebar) sidebar.classList.remove('open');
    if (backdrop) backdrop.classList.remove('open');
    if (sidebarToggle) sidebarToggle.setAttribute('aria-expanded', 'false');
  }

  if (sidebarToggle && sidebar) {
    sidebarToggle.addEventListener('click', () => {
      const open = sidebar.classList.toggle('open');
      if (backdrop) backdrop.classList.toggle('open', open);
      sidebarToggle.setAttribute('aria-expanded', String(open));
    });
  }
  if (backdrop) {
    backdrop.addEventListener('click', closeDrawer);
  }

  function renderPager(currentSlug) {
    if (!pagerEl) return;
    const idx = specs.findIndex(s => s.slug === currentSlug);
    if (idx === -1) {
      pagerEl.innerHTML = '';
      return;
    }
    const prev = idx > 0 ? specs[idx - 1] : null;
    const next = idx + 1 < specs.length ? specs[idx + 1] : null;
    pagerEl.innerHTML = '';

    if (prev) {
      const btn = document.createElement('button');
      btn.className = 'pager-btn prev';
      btn.type = 'button';
      btn.innerHTML = `<span class="pager-label">← Anterior</span><span class="pager-title">${escapeHtml(prev.title)}</span>`;
      btn.addEventListener('click', () => selectSpec(prev.slug));
      pagerEl.appendChild(btn);
    }
    if (next) {
      const btn = document.createElement('button');
      btn.className = 'pager-btn next';
      btn.type = 'button';
      btn.innerHTML = `<span class="pager-label">Siguiente →</span><span class="pager-title">${escapeHtml(next.title)}</span>`;
      btn.addEventListener('click', () => selectSpec(next.slug));
      pagerEl.appendChild(btn);
    }
  }

  function selectSpec(slug) {
    const spec = specs.find(s => s.slug === slug) || specs[0];
    if (!spec) return;
    view.innerHTML = renderMarkdown(spec.content);
    view.querySelectorAll('.doc-copy-btn').forEach(btn => {
      const codeEl = btn.closest('.doc-code-wrap')?.querySelector('code');
      if (codeEl) {
        attachCopyHandler(btn, () => codeEl.textContent || '');
      }
    });
    nav.querySelectorAll('.doc-nav-item').forEach(btn => {
      btn.classList.toggle('active', btn.dataset.slug === spec.slug);
    });
    renderPager(spec.slug);
    window.location.hash = spec.slug;
    closeDrawer();
    window.scrollTo({ top: 0, behavior: 'smooth' });
  }

  function renderNavList(filterText = '') {
    const q = filterText.trim().toLowerCase();
    const filtered = q
      ? specs.filter(s => s.title.toLowerCase().includes(q) || s.slug.toLowerCase().includes(q) || s.content.toLowerCase().includes(q))
      : specs;
    nav.innerHTML = '';
    if (countEl) countEl.textContent = String(filtered.length);
    const activeSlug = window.location.hash.replace('#', '') || specs[0]?.slug;
    filtered.forEach(spec => {
      const btn = document.createElement('button');
      btn.className = 'doc-nav-item';
      btn.dataset.slug = spec.slug;
      btn.textContent = spec.title;
      btn.classList.toggle('active', spec.slug === activeSlug);
      btn.addEventListener('click', () => selectSpec(spec.slug));
      nav.appendChild(btn);
    });
  }

  if (searchInput) {
    searchInput.addEventListener('input', () => renderNavList(searchInput.value));
  }

  renderNavList('');
  const initial = window.location.hash.replace('#', '') || specs[0]?.slug;
  selectSpec(initial);
}

document.addEventListener('DOMContentLoaded', () => {
  initMobileNav();
  initLandingComparator();
  initDocsPortal();
});
