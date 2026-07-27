const API_BASE = '';
const BRAINDB_RUNTIME = 'braindb';

let terminalUser = localStorage.getItem('braindbApiUser') || 'anonymous';
let terminalDatabase = localStorage.getItem('braindbTerminalDatabase') || 'master';
let terminalRuntime = localStorage.getItem('braindbTerminalRuntime') || BRAINDB_RUNTIME;
const commandHistory = {
    braindb: [],
    python: [],
    powershell: [],
};
let historyIndex = -1;

document.addEventListener('DOMContentLoaded', () => {
    document.getElementById('terminal-form').addEventListener('submit', executeTerminalCommand);
    document.getElementById('terminal-clear-btn').addEventListener('click', clearTerminalOutput);
    document.getElementById('terminal-input').addEventListener('keydown', handleHistoryNavigation);
    document.getElementById('terminal-runtime-select').addEventListener('change', handleRuntimeChange);
    document.getElementById('terminal-runtime-select').value = terminalRuntime;
    renderTerminalBanner();
    updateTerminalPrompt();
    updateRuntimeUi();
});

function renderTerminalBanner() {
    const output = document.getElementById('terminal-output');
    output.innerHTML = '';
    appendTerminalLine(`${runtimeLabel(terminalRuntime)} web terminal ready.`, 'terminal-info');

    if (terminalRuntime === BRAINDB_RUNTIME) {
        appendTerminalLine("Example: run 'C:\\test\\some path\\query.bql'", 'terminal-info');
    } else if (terminalRuntime === 'python') {
        appendTerminalLine("Example: print('Hello from Python')", 'terminal-info');
    } else {
        appendTerminalLine("Example: Write-Output 'Hello from PowerShell'", 'terminal-info');
    }

    if (!localStorage.getItem('braindbApiToken')) {
        appendTerminalLine('Login in the main UI first if API auth is enabled.', 'terminal-warning');
    }
}

function updateRuntimeUi() {
    const subtitle = document.getElementById('terminal-subtitle');
    const input = document.getElementById('terminal-input');

    if (terminalRuntime === BRAINDB_RUNTIME) {
        subtitle.textContent = "Run BrainDB commands, including run 'C:\\path\\script.bql'.";
        input.placeholder = 'Type a BrainDB command...';
    } else if (terminalRuntime === 'python') {
        subtitle.textContent = 'Run one Python command per request. Session state is not persisted between commands.';
        input.placeholder = 'Type a Python command...';
    } else {
        subtitle.textContent = 'Run one PowerShell command per request. Session state is not persisted between commands.';
        input.placeholder = 'Type a PowerShell command...';
    }
}

function updateTerminalPrompt() {
    terminalUser = localStorage.getItem('braindbApiUser') || 'anonymous';
    const prompt = terminalRuntime === BRAINDB_RUNTIME
        ? `${terminalUser}@braindb:${terminalDatabase}>`
        : `${terminalUser}@${terminalRuntime}>`;
    document.getElementById('terminal-prompt-label').textContent = prompt;
}

async function executeTerminalCommand(event) {
    event.preventDefault();

    const input = document.getElementById('terminal-input');
    const command = input.value.trim();
    if (!command) {
        return;
    }

    appendTerminalLine(`${document.getElementById('terminal-prompt-label').textContent} ${command}`, 'terminal-command');
    commandHistory[terminalRuntime].push(command);
    historyIndex = commandHistory[terminalRuntime].length;
    input.value = '';

    try {
        const response = await fetch(`${API_BASE}/api/terminal/execute`, {
            method: 'POST',
            headers: buildTerminalHeaders(),
            body: JSON.stringify({
                runtime: terminalRuntime,
                command,
                database: terminalRuntime === BRAINDB_RUNTIME ? terminalDatabase : null,
            }),
        });

        const payload = await response.json();
        if (payload.current_database) {
            terminalDatabase = payload.current_database;
            localStorage.setItem('braindbTerminalDatabase', terminalDatabase);
        }
        if (payload.runtime) {
            terminalRuntime = payload.runtime;
            document.getElementById('terminal-runtime-select').value = terminalRuntime;
            localStorage.setItem('braindbTerminalRuntime', terminalRuntime);
        }
        updateTerminalPrompt();
        updateRuntimeUi();

        if (payload.message) {
            appendTerminalLine(payload.message, payload.success ? 'terminal-success' : 'terminal-error');
        }

        appendProcessOutput(payload.stdout, 'terminal-info');
        appendProcessOutput(payload.stderr, 'terminal-warning');

        if (payload.columns && payload.rows) {
            appendTerminalTable(payload.columns, payload.rows);
        }

        if (!response.ok && !payload.message) {
            appendTerminalLine(`Command failed with status ${response.status}.`, 'terminal-error');
        }
    } catch (error) {
        console.error('Terminal command failed:', error);
        appendTerminalLine(error.message || 'Failed to execute terminal command.', 'terminal-error');
    }
}

function handleRuntimeChange(event) {
    terminalRuntime = event.target.value;
    localStorage.setItem('braindbTerminalRuntime', terminalRuntime);
    historyIndex = commandHistory[terminalRuntime].length;
    updateRuntimeUi();
    updateTerminalPrompt();
    renderTerminalBanner();
}

function buildTerminalHeaders() {
    const headers = {
        'Content-Type': 'application/json',
    };
    const token = localStorage.getItem('braindbApiToken');
    if (token) {
        headers.Authorization = `Bearer ${token}`;
    }
    return headers;
}

function appendTerminalLine(text, className = '') {
    const output = document.getElementById('terminal-output');
    const line = document.createElement('div');
    line.className = `terminal-line ${className}`.trim();
    line.textContent = text;
    output.appendChild(line);
    output.scrollTop = output.scrollHeight;
}

function appendProcessOutput(text, className) {
    if (!text) {
        return;
    }
    text.split('\n').forEach(line => appendTerminalLine(line, className));
}

function appendTerminalTable(columns, rows) {
    const output = document.getElementById('terminal-output');
    const wrapper = document.createElement('div');
    wrapper.className = 'terminal-table-wrapper';

    const table = document.createElement('table');
    table.className = 'terminal-table';

    const head = document.createElement('thead');
    const headRow = document.createElement('tr');
    columns.forEach(column => {
        const cell = document.createElement('th');
        cell.textContent = column;
        headRow.appendChild(cell);
    });
    head.appendChild(headRow);
    table.appendChild(head);

    const body = document.createElement('tbody');
    rows.forEach(row => {
        const rowElement = document.createElement('tr');
        row.forEach(value => {
            const cell = document.createElement('td');
            cell.textContent = value;
            rowElement.appendChild(cell);
        });
        body.appendChild(rowElement);
    });
    table.appendChild(body);
    wrapper.appendChild(table);
    output.appendChild(wrapper);
    output.scrollTop = output.scrollHeight;
}

function clearTerminalOutput() {
    renderTerminalBanner();
}

function handleHistoryNavigation(event) {
    const history = commandHistory[terminalRuntime];
    if (!history.length) {
        return;
    }

    if (event.key === 'ArrowUp') {
        event.preventDefault();
        historyIndex = Math.max(0, historyIndex - 1);
        event.target.value = history[historyIndex];
    } else if (event.key === 'ArrowDown') {
        event.preventDefault();
        historyIndex = Math.min(history.length, historyIndex + 1);
        event.target.value = historyIndex >= history.length ? '' : history[historyIndex];
    }
}

function runtimeLabel(runtime) {
    if (runtime === BRAINDB_RUNTIME) {
        return 'BrainDB';
    }
    if (runtime === 'python') {
        return 'Python';
    }
    return 'PowerShell';
}
