// API Base URL
const API_BASE = '';

// State
let currentDatabase = 'master';
let databases = [];
let apiToken = localStorage.getItem('braindbApiToken') || '';
let currentUser = localStorage.getItem('braindbApiUser') || '';
let authProfile = null;
let adminOverview = null;
let generatedEndpointSettings = null;
let managedEndpoints = [];
let userModalMode = 'create';
let editingUsername = null;
let endpointModalMode = 'create';
let editingEndpointSlug = null;

// Initialize
document.addEventListener('DOMContentLoaded', async () => {
    updateAuthUI();
    updateCurrentDatabaseLabel();
    setupEventListeners();
    await loadDatabases();
    await refreshAuthenticatedViews();
});

// Event Listeners
function setupEventListeners() {
    document.getElementById('execute-btn').addEventListener('click', executeQuery);
    document.getElementById('explain-btn').addEventListener('click', explainQuery);
    document.getElementById('convert-endpoint-btn').addEventListener('click', openConvertToEndpointFromEditor);
    document.getElementById('save-query-btn').addEventListener('click', saveQueryToFile);
    document.getElementById('save-btn').addEventListener('click', saveToStorage);
    document.getElementById('clear-btn').addEventListener('click', clearEditor);
    document.getElementById('refresh-btn').addEventListener('click', loadDatabases);
    document.getElementById('terminal-btn').addEventListener('click', openTerminalPage);
    document.getElementById('login-btn').addEventListener('click', login);
    document.getElementById('logout-btn').addEventListener('click', logout);
    document.getElementById('close-user-modal').addEventListener('click', closeUserModal);
    document.getElementById('user-form-cancel').addEventListener('click', closeUserModal);
    document.getElementById('user-form').addEventListener('submit', saveUserFromModal);
    document.getElementById('close-properties-modal').addEventListener('click', closePropertiesModal);
    document.getElementById('properties-modal-close-btn').addEventListener('click', closePropertiesModal);
    document.getElementById('close-endpoint-settings-modal').addEventListener('click', closeEndpointSettingsModal);
    document.getElementById('endpoint-settings-cancel').addEventListener('click', closeEndpointSettingsModal);
    document.getElementById('endpoint-settings-form').addEventListener('submit', saveGeneratedEndpointSettings);
    document.getElementById('close-endpoint-modal').addEventListener('click', closeEndpointModal);
    document.getElementById('endpoint-form-cancel').addEventListener('click', closeEndpointModal);
    document.getElementById('endpoint-form').addEventListener('submit', saveEndpointFromModal);
    document.getElementById('endpoint-detect-params-btn').addEventListener('click', refreshEndpointParamsFromModalQuery);
    document.getElementById('help-btn').addEventListener('click', toggleHelpMenu);
    document.getElementById('help-docs-link').addEventListener('click', openBrainDbHelp);
    document.getElementById('help-api-docs-link').addEventListener('click', openApiDocs);
    document.getElementById('endpoint-form-name').addEventListener('input', handleEndpointNameInput);
    document.getElementById('endpoint-form-slug').addEventListener('input', handleEndpointSlugInput);
    document.getElementById('endpoint-form-database').addEventListener('change', updateEndpointPreviewUrl);
    document.getElementById('endpoint-form-default-format').addEventListener('change', syncDefaultFormatSelection);
    document.getElementById('endpoint-format-json').addEventListener('change', syncEndpointAllowedFormats);
    document.getElementById('endpoint-format-xml').addEventListener('change', syncEndpointAllowedFormats);
    document.getElementById('endpoint-format-protobuf').addEventListener('change', syncEndpointAllowedFormats);
    window.addEventListener('click', (e) => {
        const userModal = document.getElementById('user-modal');
        const propertiesModal = document.getElementById('properties-modal');
        const endpointSettingsModal = document.getElementById('endpoint-settings-modal');
        const endpointModal = document.getElementById('endpoint-modal');
        if (e.target === userModal) {
            closeUserModal();
        }
        if (e.target === propertiesModal) {
            closePropertiesModal();
        }
        if (e.target === endpointSettingsModal) {
            closeEndpointSettingsModal();
        }
        if (e.target === endpointModal) {
            closeEndpointModal();
        }
        if (!e.target.closest('.help-menu')) {
            hideHelpMenu();
        }
        if (!e.target.closest('#tree-context-menu')) {
            hideContextMenu();
        }
    });
    window.addEventListener('keydown', (e) => {
        if (e.key === 'Escape') {
            hideHelpMenu();
            closeUserModal();
            closePropertiesModal();
            closeEndpointSettingsModal();
            closeEndpointModal();
            hideContextMenu();
        }
    });

    // Ctrl+Enter to execute
    document.getElementById('sql-editor').addEventListener('keydown', (e) => {
        if (e.ctrlKey && e.key === 'Enter') {
            executeQuery();
        } else if (e.ctrlKey && e.key.toLowerCase() === 's') {
            e.preventDefault();
            saveQueryToFile();
        }
    });
}

async function refreshAuthenticatedViews() {
    await loadAuthProfile();
    await loadAdminOverview();
    await loadGeneratedEndpointSettings();
    await loadGeneratedEndpoints();
}

function updateAuthUI() {
    const authStatus = document.getElementById('auth-status');
    const loginBtn = document.getElementById('login-btn');
    const logoutBtn = document.getElementById('logout-btn');

    if (apiToken && currentUser) {
        authStatus.innerHTML = `API: <strong>${currentUser}</strong>`;
        loginBtn.style.display = 'none';
        logoutBtn.style.display = 'inline-block';
    } else {
        authStatus.innerHTML = 'API: <strong>anonymous</strong>';
        loginBtn.style.display = 'inline-block';
        logoutBtn.style.display = 'none';
    }
}

function updateCurrentDatabaseLabel() {
    document.getElementById('current-database').innerHTML = `Database: <strong>${currentDatabase}</strong>`;
}

async function apiFetch(path, options = {}) {
    const { ignoreAuthErrors = false, ...fetchOptions } = options;
    const headers = {
        ...(fetchOptions.headers || {}),
    };

    if (apiToken) {
        headers.Authorization = `Bearer ${apiToken}`;
    }

    const response = await fetch(`${API_BASE}${path}`, {
        ...fetchOptions,
        headers,
    });

    if (!ignoreAuthErrors && (response.status === 401 || response.status === 403)) {
        let message = 'Authentication required';
        try {
            const result = await response.clone().json();
            if (result.message) {
                message = result.message;
            }
        } catch (error) {
            console.error('Failed to parse auth error response:', error);
        }
        throw new Error(message);
    }

    return response;
}

async function login() {
    const username = window.prompt('API username:');
    if (!username) {
        return;
    }

    const password = window.prompt('API password:');
    if (!password) {
        return;
    }

    await loginWithCredentials(username, password);
}

async function loginWithCredentials(username, password) {
    try {
        const response = await fetch(`${API_BASE}/api/auth/login`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
            },
            body: JSON.stringify({ username, password }),
        });

        const result = await response.json();
        if (!response.ok || !result.token) {
            throw new Error(result.message || 'Login failed');
        }

        apiToken = result.token;
        currentUser = username;
        localStorage.setItem('braindbApiToken', apiToken);
        localStorage.setItem('braindbApiUser', currentUser);
        updateAuthUI();
        await loadDatabases();
        await refreshAuthenticatedViews();
        showSuccess(`Logged in as ${username}`);
    } catch (error) {
        console.error('Login failed:', error);
        showError(error.message || 'Login failed');
    }
}

function logout() {
    apiToken = '';
    currentUser = '';
    authProfile = null;
    adminOverview = null;
    generatedEndpointSettings = null;
    managedEndpoints = [];
    localStorage.removeItem('braindbApiToken');
    localStorage.removeItem('braindbApiUser');
    updateAuthUI();
    loadDatabases();
    refreshAuthenticatedViews();
    showSuccess('Logged out');
}

async function loadAuthProfile() {
    if (!apiToken) {
        authProfile = null;
        renderTree();
        return;
    }

    try {
        const response = await apiFetch('/api/auth/profile', { ignoreAuthErrors: true });
        if (response.status === 401 || response.status === 403) {
            authProfile = null;
            renderTree();
            return;
        }

        if (!response.ok) {
            const result = await response.json();
            throw new Error(result.message || 'Failed to load auth profile');
        }

        authProfile = await response.json();
        renderTree();
    } catch (error) {
        authProfile = null;
        console.error('Error loading auth profile:', error);
        renderTree();
    }
}

// Load Databases
async function loadDatabases() {
    try {
        const response = await apiFetch(`/api/databases`);
        databases = await response.json();
        if (databases.length > 0 && !databases.some(db => db.name === currentDatabase)) {
            currentDatabase = databases[0].name;
            updateCurrentDatabaseLabel();
        }
        renderTree();
    } catch (error) {
        console.error('Error loading databases:', error);
        showError(error.message || 'Failed to load databases');
    }
}

async function loadAdminOverview() {
    try {
        const response = await apiFetch('/api/admin/overview', { ignoreAuthErrors: true });
        if (response.status === 401 || response.status === 403) {
            adminOverview = null;
            hideContextMenu();
            closeUserModal();
            closePropertiesModal();
            renderTree();
            return;
        }

        if (!response.ok) {
            const result = await response.json();
            throw new Error(result.message || 'Failed to load admin overview');
        }

        adminOverview = await response.json();
        renderTree();
    } catch (error) {
        adminOverview = null;
        console.error('Error loading admin overview:', error);
        renderTree();
    }
}

async function loadGeneratedEndpointSettings() {
    if (!authProfile?.is_server_admin) {
        generatedEndpointSettings = null;
        renderTree();
        return;
    }

    try {
        const response = await apiFetch('/api/admin/generated-endpoint-settings');
        const result = await response.json();
        if (!response.ok) {
            throw new Error(result.message || 'Failed to load generated endpoint settings');
        }
        generatedEndpointSettings = result;
        renderTree();
    } catch (error) {
        generatedEndpointSettings = null;
        console.error('Error loading generated endpoint settings:', error);
        renderTree();
    }
}

async function loadGeneratedEndpoints() {
    if (!authProfile?.is_server_admin && !authProfile?.endpoint_authoring_enabled) {
        managedEndpoints = [];
        renderTree();
        return;
    }

    try {
        const response = await apiFetch('/api/user-endpoints');
        const result = await response.json();
        if (!response.ok) {
            throw new Error(result.message || 'Failed to load generated endpoints');
        }
        managedEndpoints = result;
        renderTree();
    } catch (error) {
        managedEndpoints = [];
        console.error('Error loading generated endpoints:', error);
        renderTree();
    }
}

function roleForDatabase(grants, database) {
    const match = grants.find(grant => grant.database === database);
    return match ? match.role : 'none';
}

function collectGrantSelections(scope) {
    return Array.from(scope.querySelectorAll('.grant-select'))
        .filter(select => select.value !== 'none')
        .map(select => ({
            database: select.dataset.database,
            role: select.value,
        }));
}

function renderGrantSelectors(grants, databaseNames, options = {}) {
    const { disabled = false } = options;
    return databaseNames.map(database => {
        const currentRole = roleForDatabase(grants, database);
        return `
            <div class="grant-row">
                <span>${database}</span>
                <select class="grant-select" data-database="${database}" ${disabled ? 'disabled' : ''}>
                    <option value="none" ${currentRole === 'none' ? 'selected' : ''}>No access</option>
                    <option value="read" ${currentRole === 'read' ? 'selected' : ''}>Read</option>
                    <option value="write" ${currentRole === 'write' ? 'selected' : ''}>Write</option>
                    <option value="owner" ${currentRole === 'owner' ? 'selected' : ''}>Owner</option>
                </select>
            </div>
        `;
    }).join('');
}

function renderSecurityTree(treeView) {
    if (!adminOverview) {
        return;
    }

    const securityNode = createTreeNode('Security', '🔒', true);
    treeView.appendChild(securityNode);

    const securityChildren = document.createElement('div');
    securityChildren.className = 'tree-children';
    securityChildren.style.display = 'none';
    treeView.appendChild(securityChildren);

    securityNode.addEventListener('click', () => toggleNode(securityNode, securityChildren));

    if (adminOverview) {
        const usersFolder = createTreeNode(
            `Users (${adminOverview.bootstrap_required ? 0 : adminOverview.logins.length})`,
            '👤',
            true
        );
        securityChildren.appendChild(usersFolder);

        const usersContainer = document.createElement('div');
        usersContainer.className = 'tree-children';
        usersContainer.style.display = 'none';
        securityChildren.appendChild(usersContainer);

        usersFolder.addEventListener('click', () => {
            toggleNode(usersFolder, usersContainer);
            populateUsersContainer(usersContainer);
        });

        if (adminOverview.bootstrap_required || adminOverview.is_server_admin) {
            attachContextMenu(usersFolder, [
                {
                    label: adminOverview.bootstrap_required ? 'Create bootstrap admin' : 'Add new user',
                    action: () => openUserModal(adminOverview.bootstrap_required ? 'bootstrap' : 'create'),
                },
            ]);
        }
    }

    if (authProfile?.is_server_admin) {
        const settingsNode = createTreeNode('Settings', '⚙', false);
        settingsNode.classList.add('tree-node-leaf');
        settingsNode.addEventListener('click', openEndpointSettingsModal);
        attachContextMenu(settingsNode, [
            { label: 'Edit settings', action: openEndpointSettingsModal },
        ]);
        securityChildren.appendChild(settingsNode);
    }

}

function populateUsersContainer(container) {
    container.innerHTML = '';

    if (!adminOverview) {
        return;
    }

    if (adminOverview.bootstrap_required) {
        const placeholder = createTreeNode('No users configured', '•');
        placeholder.classList.add('tree-node-muted');
        placeholder.addEventListener('click', () => openUserModal('bootstrap'));
        container.appendChild(placeholder);
        return;
    }

    adminOverview.logins.forEach(login => {
        const tags = [];
        if (login.api_enabled) tags.push('API');
        if (login.tcp_enabled) tags.push('TCP');
        if (login.python_enabled) tags.push('PY');
        if (login.powershell_enabled) tags.push('PS');
        if (login.endpoint_authoring_enabled) tags.push('EP');
        const suffix = tags.length ? ` [${tags.join(', ')}]` : '';
        const userNode = createTreeNode(`${login.username}${suffix}`, '👤');
        userNode.classList.add('tree-node-leaf');
        userNode.addEventListener('click', () => {
            if (adminOverview.is_server_admin) {
                openUserModal('edit', login.username);
            }
        });

        if (adminOverview.is_server_admin) {
            attachContextMenu(userNode, [
                { label: 'Edit user', action: () => openUserModal('edit', login.username) },
            ]);
        }

        container.appendChild(userNode);
    });
}

function populateGeneratedEndpointsContainer(container, endpoints = managedEndpoints) {
    container.innerHTML = '';

    if (!endpoints.length) {
        const placeholder = createTreeNode('No generated endpoints', '•');
        placeholder.classList.add('tree-node-muted');
        placeholder.addEventListener('click', openConvertToEndpointFromEditor);
        container.appendChild(placeholder);
        return;
    }

    endpoints.forEach(endpoint => {
        const endpointNode = createTreeNode(endpoint.slug, '🌐');
        endpointNode.classList.add('tree-node-leaf');
        endpointNode.addEventListener('click', () => showEndpointProperties(endpoint));

        const menuItems = [
            { label: 'Properties', action: () => showEndpointProperties(endpoint) },
            { label: 'Copy URL', action: () => copyEndpointUrl(endpoint.preview_url) },
        ];

        if (endpoint.can_manage) {
            menuItems.splice(1, 0, { label: 'Edit', action: () => openEndpointModal('edit', endpoint.slug) });
            menuItems.push({ label: 'Delete', action: () => deleteGeneratedEndpoint(endpoint.slug) });
        }

        attachContextMenu(endpointNode, menuItems);
        container.appendChild(endpointNode);
    });
}

function renderEndpointsTree(treeView) {
    const canUseEndpointUi = !!(authProfile?.is_server_admin || authProfile?.endpoint_authoring_enabled);
    if (!canUseEndpointUi) {
        return;
    }

    const endpointsNode = createTreeNode(`Endpoints (${managedEndpoints.length})`, '🌐', true);
    treeView.appendChild(endpointsNode);

    const endpointsChildren = document.createElement('div');
    endpointsChildren.className = 'tree-children';
    endpointsChildren.style.display = 'none';
    treeView.appendChild(endpointsChildren);

    endpointsNode.addEventListener('click', () => {
        toggleNode(endpointsNode, endpointsChildren);
        populateEndpointDatabaseGroups(endpointsChildren);
    });

    attachContextMenu(endpointsNode, [
        {
            label: 'Create from current query',
            action: () => openConvertToEndpointFromEditor(),
        },
    ]);
}

function populateEndpointDatabaseGroups(container) {
    container.innerHTML = '';

    const groups = groupManagedEndpointsByDatabase();
    if (!groups.length) {
        const placeholder = createTreeNode('No endpoints configured', '•');
        placeholder.classList.add('tree-node-muted');
        placeholder.addEventListener('click', openConvertToEndpointFromEditor);
        container.appendChild(placeholder);
        return;
    }

    groups.forEach(group => {
        const databaseNode = createTreeNode(`${group.database} (${group.endpoints.length})`, '📊', true);
        container.appendChild(databaseNode);

        const databaseChildren = document.createElement('div');
        databaseChildren.className = 'tree-children';
        databaseChildren.style.display = 'none';
        container.appendChild(databaseChildren);

        databaseNode.addEventListener('click', () => {
            toggleNode(databaseNode, databaseChildren);
            populateGeneratedEndpointsContainer(databaseChildren, group.endpoints);
        });

        attachContextMenu(databaseNode, [
            {
                label: 'Create from current query',
                action: () => openConvertToEndpointFromEditor(group.database),
            },
        ]);
    });
}

function groupManagedEndpointsByDatabase() {
    const groups = new Map();
    managedEndpoints.forEach(endpoint => {
        if (!groups.has(endpoint.database)) {
            groups.set(endpoint.database, []);
        }
        groups.get(endpoint.database).push(endpoint);
    });

    const orderedNames = [
        ...databases.map(db => db.name).filter(name => groups.has(name)),
        ...Array.from(groups.keys())
            .filter(name => !databases.some(db => db.name === name))
            .sort((left, right) => left.localeCompare(right)),
    ];

    return orderedNames.map(database => ({
        database,
        endpoints: groups.get(database).slice().sort((left, right) => left.slug.localeCompare(right.slug)),
    }));
}

function attachContextMenu(element, items) {
    element.addEventListener('contextmenu', (event) => {
        event.preventDefault();
        showContextMenu(event.clientX, event.clientY, items);
    });
}

function showContextMenu(x, y, items) {
    const menu = document.getElementById('tree-context-menu');
    menu.innerHTML = items
        .map((item, index) => `<button type="button" class="context-menu-item" data-menu-index="${index}">${item.label}</button>`)
        .join('');
    menu.classList.remove('hidden');

    const menuRect = menu.getBoundingClientRect();
    const clampedX = Math.min(x, window.innerWidth - menuRect.width - 8);
    const clampedY = Math.min(y, window.innerHeight - menuRect.height - 8);
    menu.style.left = `${Math.max(8, clampedX)}px`;
    menu.style.top = `${Math.max(8, clampedY)}px`;

    menu.querySelectorAll('.context-menu-item').forEach(button => {
        button.addEventListener('click', () => {
            hideContextMenu();
            items[Number(button.dataset.menuIndex)].action();
        });
    });
}

function hideContextMenu() {
    document.getElementById('tree-context-menu').classList.add('hidden');
}

function buildDatabaseMenuItems(database) {
    const items = [
        {
            label: 'Properties',
            action: () => openPropertiesModal(
                `Database Properties: ${database.name}`,
                [
                    { label: 'Name', value: database.name },
                    { label: 'File path', value: database.file_path || '(not set)' },
                    { label: 'Size (bytes)', value: String(database.size_bytes ?? 0) },
                    { label: 'Current database', value: currentDatabase === database.name ? 'Yes' : 'No' },
                ],
            ),
        },
    ];

    if (adminOverview?.is_server_admin && database.name !== 'master') {
        items.push({
            label: 'Drop',
            action: () => dropManagedDatabase(database.name),
        });
    }

    return items;
}

function openUserModal(mode, username = null) {
    userModalMode = mode;
    editingUsername = username;

    const modal = document.getElementById('user-modal');
    const title = document.getElementById('user-modal-title');
    const description = document.getElementById('user-modal-description');
    const usernameInput = document.getElementById('user-form-username');
    const passwordInput = document.getElementById('user-form-password');
    const apiInput = document.getElementById('user-form-api');
    const tcpInput = document.getElementById('user-form-tcp');
    const pythonInput = document.getElementById('user-form-python');
    const powershellInput = document.getElementById('user-form-powershell');
    const endpointAuthoringInput = document.getElementById('user-form-endpoints');
    const grantsContainer = document.getElementById('user-form-grants');
    const submitButton = document.getElementById('user-form-submit');

    const login = username ? adminOverview?.logins.find(item => item.username === username) : null;
    usernameInput.disabled = mode === 'edit';

    if (mode === 'bootstrap') {
        title.textContent = 'Create Bootstrap Admin';
        description.textContent = 'Create the first administrator. It will automatically receive owner access on the master database.';
        usernameInput.value = '';
        passwordInput.value = '';
        passwordInput.placeholder = 'Admin password';
        apiInput.checked = true;
        tcpInput.checked = true;
        pythonInput.checked = true;
        powershellInput.checked = true;
        endpointAuthoringInput.checked = true;
        grantsContainer.innerHTML = renderGrantSelectors(
            [{ database: 'master', role: 'owner' }],
            adminOverview?.databases || ['master'],
            { disabled: true }
        );
        submitButton.textContent = 'Create admin';
    } else if (mode === 'create') {
        title.textContent = 'Add New User';
        description.textContent = `Server listeners: ${adminOverview.server.https_enabled ? 'HTTPS' : 'HTTP'}://${adminOverview.server.https_host}:${adminOverview.server.https_port} | TCP ${adminOverview.server.tcp_enabled ? adminOverview.server.tcp_port : 'disabled'}`;
        usernameInput.value = '';
        passwordInput.value = '';
        passwordInput.placeholder = 'Password';
        apiInput.checked = true;
        tcpInput.checked = true;
        pythonInput.checked = false;
        powershellInput.checked = false;
        endpointAuthoringInput.checked = false;
        grantsContainer.innerHTML = renderGrantSelectors([], adminOverview.databases);
        submitButton.textContent = 'Create user';
    } else {
        title.textContent = `Edit User: ${username}`;
        description.textContent = 'Update password, channel access, and per-database grants.';
        usernameInput.value = username;
        passwordInput.value = '';
        passwordInput.placeholder = 'Leave blank to keep password';
        apiInput.checked = !!login?.api_enabled;
        tcpInput.checked = !!login?.tcp_enabled;
        pythonInput.checked = !!login?.python_enabled;
        powershellInput.checked = !!login?.powershell_enabled;
        endpointAuthoringInput.checked = !!login?.endpoint_authoring_enabled;
        grantsContainer.innerHTML = renderGrantSelectors(login?.grants || [], adminOverview.databases);
        submitButton.textContent = 'Save changes';
    }

    modal.style.display = 'block';
    hideContextMenu();
    usernameInput.focus();
}

function closeUserModal() {
    document.getElementById('user-modal').style.display = 'none';
}

function openPropertiesModal(title, properties) {
    document.getElementById('properties-modal-title').textContent = title;
    const content = document.getElementById('properties-modal-content');
    content.innerHTML = '';
    properties.forEach(property => {
        const label = document.createElement('div');
        label.className = 'properties-label';
        label.textContent = property.label;

        const value = document.createElement('div');
        value.className = 'properties-value';
        value.textContent = property.value;

        content.appendChild(label);
        content.appendChild(value);
    });
    document.getElementById('properties-modal').style.display = 'block';
    hideContextMenu();
}

function closePropertiesModal() {
    document.getElementById('properties-modal').style.display = 'none';
}

function showEndpointProperties(endpoint) {
    openPropertiesModal(
        `Generated Endpoint: ${endpoint.slug}`,
        [
            { label: 'Name', value: endpoint.name },
            { label: 'Slug', value: endpoint.slug },
            { label: 'Database', value: endpoint.database },
            { label: 'Default format', value: endpoint.default_format },
            { label: 'Allowed formats', value: endpoint.allowed_formats.join(', ') },
            { label: 'Created by', value: endpoint.created_by },
            { label: 'Created at', value: endpoint.created_at },
            { label: 'Updated at', value: endpoint.updated_at },
            { label: 'Preview URL', value: endpoint.preview_url },
            { label: 'Query template', value: endpoint.query_template },
        ]
    );
}

function canAuthorGeneratedEndpoints() {
    return !!(authProfile?.is_server_admin || authProfile?.endpoint_authoring_enabled);
}

function openEndpointSettingsModal() {
    if (!authProfile?.is_server_admin) {
        showError('Only a server admin can edit generated endpoint listener settings.');
        return;
    }

    const settings = generatedEndpointSettings || {
        enabled: false,
        https_enabled: false,
        host: '127.0.0.1',
        port: 9080,
        tls_cert_path: './certs/generated_endpoints.crt',
        tls_key_path: './certs/generated_endpoints.key',
    };

    document.getElementById('endpoint-settings-enabled').checked = !!settings.enabled;
    document.getElementById('endpoint-settings-https-enabled').checked = !!settings.https_enabled;
    document.getElementById('endpoint-settings-host').value = settings.host || '127.0.0.1';
    document.getElementById('endpoint-settings-port').value = settings.port || 9080;
    document.getElementById('endpoint-settings-cert').value = settings.tls_cert_path || '';
    document.getElementById('endpoint-settings-key').value = settings.tls_key_path || '';
    document.getElementById('endpoint-settings-modal').style.display = 'block';
    hideContextMenu();
}

function closeEndpointSettingsModal() {
    document.getElementById('endpoint-settings-modal').style.display = 'none';
}

async function saveGeneratedEndpointSettings(event) {
    event.preventDefault();

    try {
        const response = await apiFetch('/api/admin/generated-endpoint-settings', {
            method: 'PUT',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({
                enabled: document.getElementById('endpoint-settings-enabled').checked,
                https_enabled: document.getElementById('endpoint-settings-https-enabled').checked,
                host: document.getElementById('endpoint-settings-host').value.trim(),
                port: Number(document.getElementById('endpoint-settings-port').value),
                tls_cert_path: document.getElementById('endpoint-settings-cert').value.trim(),
                tls_key_path: document.getElementById('endpoint-settings-key').value.trim(),
            }),
        });
        const result = await response.json();
        if (!response.ok || result.success === false) {
            throw new Error(result.message || 'Failed to save generated endpoint settings');
        }

        closeEndpointSettingsModal();
        await loadAuthProfile();
        await loadGeneratedEndpointSettings();
        await loadGeneratedEndpoints();
        showSuccess(result.message || 'Generated endpoint settings saved');
    } catch (error) {
        console.error('Save generated endpoint settings failed:', error);
        showError(error.message || 'Failed to save generated endpoint settings');
    }
}

function openConvertToEndpointFromEditor(databaseOverride = null) {
    if (!canAuthorGeneratedEndpoints()) {
        showError('Your login does not have permission to create generated endpoints.');
        return;
    }

    const sql = document.getElementById('sql-editor').value.trim();
    if (!sql) {
        showError('Write a query first, then convert it to an endpoint.');
        return;
    }

    const draft = buildEndpointDraft(sql);
    if (databaseOverride) {
        draft.database = databaseOverride;
    }
    openEndpointModal('create', null, draft);
}

function openEndpointModal(mode, slug = null, draft = null) {
    endpointModalMode = mode;
    editingEndpointSlug = slug;

    const endpoint = slug ? managedEndpoints.find(item => item.slug === slug) : null;
    const modal = document.getElementById('endpoint-modal');
    const title = document.getElementById('endpoint-modal-title');
    const description = document.getElementById('endpoint-modal-description');
    const nameInput = document.getElementById('endpoint-form-name');
    const slugInput = document.getElementById('endpoint-form-slug');
    const databaseSelect = document.getElementById('endpoint-form-database');
    const queryInput = document.getElementById('endpoint-form-query');
    const defaultFormatSelect = document.getElementById('endpoint-form-default-format');
    const submitButton = document.getElementById('endpoint-form-submit');

    databaseSelect.innerHTML = databases
        .map(db => `<option value="${db.name}">${db.name}</option>`)
        .join('');

    if (mode === 'edit' && endpoint) {
        title.textContent = `Edit Endpoint: ${endpoint.slug}`;
        description.textContent = 'Update the generated endpoint metadata, query template, parameters, and formats.';
        nameInput.value = endpoint.name;
        slugInput.value = endpoint.slug;
        slugInput.dataset.auto = 'false';
        databaseSelect.value = endpoint.database;
        queryInput.value = endpoint.query_template;
        defaultFormatSelect.value = endpoint.default_format;
        setEndpointAllowedFormats(endpoint.allowed_formats);
        renderEndpointParameters(endpoint.parameters);
        submitButton.textContent = 'Save endpoint';
    } else {
        const seed = draft || buildEndpointDraft(document.getElementById('sql-editor').value);
        title.textContent = 'Convert Query to Endpoint';
        description.textContent = 'Generated endpoints are currently read-only and execute as the authenticated caller with the same JWT bearer model as the main BrainDB API.';
        nameInput.value = seed.name;
        slugInput.value = seed.slug;
        slugInput.dataset.auto = 'true';
        databaseSelect.value = seed.database || currentDatabase;
        queryInput.value = seed.query_template;
        defaultFormatSelect.value = seed.default_format;
        setEndpointAllowedFormats(seed.allowed_formats);
        renderEndpointParameters(seed.parameters);
        submitButton.textContent = 'Create endpoint';
    }

    updateEndpointPreviewUrl();
    modal.style.display = 'block';
    hideContextMenu();
    nameInput.focus();
}

function closeEndpointModal() {
    document.getElementById('endpoint-modal').style.display = 'none';
}

function buildEndpointDraft(sql) {
    const cleanedSql = (sql || '').trim();
    const detectResult = detectEndpointParameters(cleanedSql);
    const target = inferEndpointTargetName(detectResult.query_template);
    const suggestedName = target ? `${target} endpoint` : 'Generated endpoint';
    const slug = slugify(target || `endpoint-${Date.now()}`);

    return {
        name: suggestedName,
        slug,
        database: currentDatabase,
        query_template: detectResult.query_template,
        parameters: detectResult.parameters,
        default_format: 'json',
        allowed_formats: ['json'],
    };
}

function detectEndpointParameters(sql) {
    const declareRegex = /^\s*declare\s+@([a-zA-Z_][a-zA-Z0-9_]*)\s+([a-zA-Z0-9_()]+)\s*;?\s*$/i;
    const lines = (sql || '').split(/\r?\n/);
    const declaredTypes = new Map();
    const bodyLines = [];

    lines.forEach(line => {
        const match = line.match(declareRegex);
        if (match) {
            declaredTypes.set(match[1], mapEndpointType(match[2]));
        } else {
            bodyLines.push(line);
        }
    });

    const queryTemplate = bodyLines.join('\n').trim().replace(/;+\s*$/, '');
    const placeholderRegex = /@([a-zA-Z_][a-zA-Z0-9_]*)/g;
    const parameters = [];
    const seen = new Set();
    let match;
    while ((match = placeholderRegex.exec(queryTemplate)) !== null) {
        const name = match[1];
        if (seen.has(name)) {
            continue;
        }
        seen.add(name);
        parameters.push({
            name,
            data_type: declaredTypes.get(name) || 'varchar',
            source: 'query',
        });
    }

    return { query_template: queryTemplate, parameters };
}

function mapEndpointType(typeName) {
    const normalized = (typeName || '').toLowerCase();
    if (normalized.startsWith('varchar') || normalized.startsWith('nvarchar')) {
        return 'varchar';
    }
    if (normalized === 'int') {
        return 'int';
    }
    if (normalized === 'float' || normalized === 'double' || normalized === 'real') {
        return 'float';
    }
    if (normalized === 'bool' || normalized === 'boolean') {
        return 'boolean';
    }
    if (normalized === 'date') {
        return 'date';
    }
    if (normalized === 'datetime') {
        return 'datetime';
    }
    return 'varchar';
}

function inferEndpointTargetName(queryTemplate) {
    const match = (queryTemplate || '').match(/from\s+([a-zA-Z0-9_.]+)/i);
    if (!match) {
        return '';
    }
    const target = match[1].split('.').pop() || match[1];
    return target.replace(/_/g, '-').toLowerCase();
}

function slugify(value) {
    return (value || '')
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/^-+|-+$/g, '')
        .slice(0, 64);
}

function handleEndpointNameInput() {
    const slugInput = document.getElementById('endpoint-form-slug');
    if (slugInput.dataset.auto !== 'false') {
        slugInput.value = slugify(document.getElementById('endpoint-form-name').value);
    }
    updateEndpointPreviewUrl();
}

function handleEndpointSlugInput() {
    const slugInput = document.getElementById('endpoint-form-slug');
    slugInput.dataset.auto = 'false';
    updateEndpointPreviewUrl();
}

function refreshEndpointParamsFromModalQuery() {
    const queryInput = document.getElementById('endpoint-form-query');
    const detectResult = detectEndpointParameters(queryInput.value);
    queryInput.value = detectResult.query_template;
    renderEndpointParameters(detectResult.parameters);
}

function renderEndpointParameters(parameters) {
    const container = document.getElementById('endpoint-params-container');
    container.innerHTML = '';

    if (!parameters.length) {
        container.innerHTML = '<div class="admin-meta">No parameters detected. Add placeholders like <code>@id</code> or declare them with <code>DECLARE @id INT</code>.</div>';
        return;
    }

    parameters.forEach((parameter, index) => {
        const row = document.createElement('div');
        row.className = 'endpoint-param-row';
        row.innerHTML = `
            <input class="admin-input endpoint-param-name" type="text" value="${escapeHtml(parameter.name || '')}" data-index="${index}" />
            <select class="admin-input endpoint-param-type" data-index="${index}">
                ${['int', 'float', 'varchar', 'boolean', 'date', 'datetime']
                    .map(type => `<option value="${type}" ${parameter.data_type === type ? 'selected' : ''}>${type}</option>`)
                    .join('')}
            </select>
            <span class="endpoint-param-source">query string</span>
        `;
        container.appendChild(row);
    });
}

function collectEndpointParameters() {
    return Array.from(document.querySelectorAll('#endpoint-params-container .endpoint-param-row')).map(row => ({
        name: row.querySelector('.endpoint-param-name').value.trim(),
        data_type: row.querySelector('.endpoint-param-type').value,
        source: 'query',
    })).filter(parameter => parameter.name);
}

function setEndpointAllowedFormats(formats) {
    const allowed = new Set((formats || []).map(value => value.toLowerCase()));
    document.getElementById('endpoint-format-json').checked = allowed.has('json') || allowed.size === 0;
    document.getElementById('endpoint-format-xml').checked = allowed.has('xml');
    document.getElementById('endpoint-format-protobuf').checked = allowed.has('protobuf');
}

function getEndpointAllowedFormats() {
    const formats = [];
    if (document.getElementById('endpoint-format-json').checked) formats.push('json');
    if (document.getElementById('endpoint-format-xml').checked) formats.push('xml');
    if (document.getElementById('endpoint-format-protobuf').checked) formats.push('protobuf');
    return formats;
}

function syncEndpointAllowedFormats() {
    const allowed = getEndpointAllowedFormats();
    if (!allowed.length) {
        document.getElementById('endpoint-format-json').checked = true;
    }
    syncDefaultFormatSelection();
}

function syncDefaultFormatSelection() {
    const defaultFormat = document.getElementById('endpoint-form-default-format').value;
    const allowed = getEndpointAllowedFormats();
    if (!allowed.includes(defaultFormat)) {
        document.getElementById('endpoint-form-default-format').value = allowed[0] || 'json';
    }
}

function updateEndpointPreviewUrl() {
    const slugInput = document.getElementById('endpoint-form-slug');
    const previewUrl = document.getElementById('endpoint-preview-url');
    const previewNote = document.getElementById('endpoint-preview-note');
    const baseUrl = authProfile?.generated_endpoints_base_url || window.location.origin;
    const slug = slugInput.value.trim() || '{slug}';
    previewUrl.textContent = `${baseUrl}/endpoints/${slug}`;

    if (authProfile?.generated_endpoints_enabled) {
        previewNote.textContent = 'Listener is enabled. If the URL does not answer yet, restart the server after saving settings changes.';
    } else {
        previewNote.textContent = 'Listener is currently disabled. Save settings and restart the server before calling generated endpoints.';
    }
}

async function saveEndpointFromModal(event) {
    event.preventDefault();

    const name = document.getElementById('endpoint-form-name').value.trim();
    const slug = document.getElementById('endpoint-form-slug').value.trim();
    const database = document.getElementById('endpoint-form-database').value;
    const queryTemplate = document.getElementById('endpoint-form-query').value.trim();
    const defaultFormat = document.getElementById('endpoint-form-default-format').value;
    const allowedFormats = getEndpointAllowedFormats();
    const parameters = collectEndpointParameters();

    if (!name || !slug || !queryTemplate) {
        showError('Name, slug, and query template are required.');
        return;
    }
    if (!allowedFormats.length) {
        showError('Select at least one output format.');
        return;
    }

    const payload = {
        name,
        slug,
        database,
        query_template: queryTemplate,
        parameters,
        default_format: defaultFormat,
        allowed_formats: allowedFormats,
    };

    try {
        const path = endpointModalMode === 'edit'
            ? `/api/user-endpoints/${encodeURIComponent(editingEndpointSlug)}`
            : '/api/user-endpoints';
        const response = await apiFetch(path, {
            method: endpointModalMode === 'edit' ? 'PUT' : 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify(payload),
        });
        const result = await response.json();
        if (!response.ok || result.success === false) {
            throw new Error(result.message || 'Failed to save generated endpoint');
        }

        closeEndpointModal();
        await loadGeneratedEndpoints();
        showSuccess(endpointModalMode === 'edit'
            ? `Generated endpoint '${result.slug}' updated`
            : `Generated endpoint '${result.slug}' created`);
    } catch (error) {
        console.error('Save generated endpoint failed:', error);
        showError(error.message || 'Failed to save generated endpoint');
    }
}

async function deleteGeneratedEndpoint(slug) {
    const confirmed = window.confirm(`Delete generated endpoint '${slug}'?`);
    if (!confirmed) {
        return;
    }

    try {
        const response = await apiFetch(`/api/user-endpoints/${encodeURIComponent(slug)}`, {
            method: 'DELETE',
        });
        const result = await response.json();
        if (!response.ok || result.success === false) {
            throw new Error(result.message || 'Failed to delete generated endpoint');
        }

        await loadGeneratedEndpoints();
        showSuccess(result.message || `Generated endpoint '${slug}' deleted`);
    } catch (error) {
        console.error('Delete generated endpoint failed:', error);
        showError(error.message || 'Failed to delete generated endpoint');
    }
}

async function copyEndpointUrl(url) {
    try {
        await navigator.clipboard.writeText(url);
        showSuccess(`Copied endpoint URL: ${url}`);
    } catch (error) {
        console.error('Copy endpoint URL failed:', error);
        window.prompt('Copy endpoint URL:', url);
    }
}

async function saveUserFromModal(event) {
    event.preventDefault();

    const username = document.getElementById('user-form-username').value.trim();
    const password = document.getElementById('user-form-password').value;
    const apiEnabled = document.getElementById('user-form-api').checked;
    const tcpEnabled = document.getElementById('user-form-tcp').checked;
    const pythonEnabled = document.getElementById('user-form-python').checked;
    const powershellEnabled = document.getElementById('user-form-powershell').checked;
    const endpointAuthoringEnabled = document.getElementById('user-form-endpoints').checked;
    const grants = userModalMode === 'bootstrap'
        ? []
        : collectGrantSelections(document.getElementById('user-form-grants'));

    if (!username) {
        showError('Username is required');
        return;
    }

    if ((userModalMode === 'bootstrap' || userModalMode === 'create') && !password) {
        showError('Password is required');
        return;
    }

    try {
        if (userModalMode === 'bootstrap') {
            const response = await apiFetch('/api/admin/logins', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({
                    username,
                    password,
                    api_enabled: apiEnabled,
                    tcp_enabled: tcpEnabled,
                    python_enabled: pythonEnabled,
                    powershell_enabled: powershellEnabled,
                    endpoint_authoring_enabled: endpointAuthoringEnabled,
                    grants: [],
                }),
                ignoreAuthErrors: true,
            });
            const result = await response.json();
            if (!response.ok || result.success === false) {
                throw new Error(result.message || 'Failed to bootstrap admin');
            }
            closeUserModal();
            await loginWithCredentials(username, password);
            showSuccess('Bootstrap admin created');
            return;
        }

        if (userModalMode === 'create') {
            const response = await apiFetch('/api/admin/logins', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({
                    username,
                    password,
                    api_enabled: apiEnabled,
                    tcp_enabled: tcpEnabled,
                    python_enabled: pythonEnabled,
                    powershell_enabled: powershellEnabled,
                    endpoint_authoring_enabled: endpointAuthoringEnabled,
                    grants,
                }),
            });
            const result = await response.json();
            if (!response.ok || result.success === false) {
                throw new Error(result.message || 'Failed to create user');
            }
            closeUserModal();
            await loadAdminOverview();
            showSuccess(`User '${username}' created`);
            return;
        }

        const response = await apiFetch(`/api/admin/logins/${encodeURIComponent(editingUsername)}`, {
            method: 'PUT',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({
                password: password || null,
                api_enabled: apiEnabled,
                tcp_enabled: tcpEnabled,
                python_enabled: pythonEnabled,
                powershell_enabled: powershellEnabled,
                endpoint_authoring_enabled: endpointAuthoringEnabled,
                grants,
            }),
        });
        const result = await response.json();
        if (!response.ok || result.success === false) {
            throw new Error(result.message || 'Failed to update user');
        }
        closeUserModal();
        await loadAdminOverview();
        await loadGeneratedEndpoints();
        showSuccess(`User '${editingUsername}' updated`);
    } catch (error) {
        console.error('Save user failed:', error);
        showError(error.message || 'Failed to save user');
    }
}

// Render Tree View
async function renderTree() {
    const treeView = document.getElementById('tree-view');
    treeView.innerHTML = '';

    for (const db of databases) {
        const dbNode = createTreeNode(db.name, '📊', true);
        treeView.appendChild(dbNode);

        const childrenContainer = document.createElement('div');
        childrenContainer.className = 'tree-children';
        childrenContainer.style.display = 'none';

        // Tables folder
        const tablesFolder = createTreeNode('Tables', '📋', true);
        childrenContainer.appendChild(tablesFolder);
        const tablesContainer = document.createElement('div');
        tablesContainer.className = 'tree-children';
        tablesContainer.style.display = 'none';
        childrenContainer.appendChild(tablesContainer);

        // Graphs folder
        const graphsFolder = createTreeNode('Graphs', '🔗', true);
        childrenContainer.appendChild(graphsFolder);
        const graphsContainer = document.createElement('div');
        graphsContainer.className = 'tree-children';
        graphsContainer.style.display = 'none';
        childrenContainer.appendChild(graphsContainer);

        // Vectors folder
        const vectorsFolder = createTreeNode('Vectors', '🎯', true);
        childrenContainer.appendChild(vectorsFolder);
        const vectorsContainer = document.createElement('div');
        vectorsContainer.className = 'tree-children';
        vectorsContainer.style.display = 'none';
        childrenContainer.appendChild(vectorsContainer);

        // Procedures folder
        const procsFolder = createTreeNode('Procedures', '⚙️', true);
        childrenContainer.appendChild(procsFolder);
        const procsContainer = document.createElement('div');
        procsContainer.className = 'tree-children';
        procsContainer.style.display = 'none';
        childrenContainer.appendChild(procsContainer);

        // Functions folder
        const funcsFolder = createTreeNode('Functions', 'ƒ', true);
        childrenContainer.appendChild(funcsFolder);
        const funcsContainer = document.createElement('div');
        funcsContainer.className = 'tree-children';
        funcsContainer.style.display = 'none';
        childrenContainer.appendChild(funcsContainer);

        treeView.appendChild(childrenContainer);

        // Click handlers
        dbNode.addEventListener('click', () => {
            currentDatabase = db.name;
            updateCurrentDatabaseLabel();
            toggleNode(dbNode, childrenContainer);
        });
        attachContextMenu(dbNode, buildDatabaseMenuItems(db));
        tablesFolder.addEventListener('click', async () => {
            toggleNode(tablesFolder, tablesContainer);
            if (tablesContainer.children.length === 0) {
                await loadTables(db.name, tablesContainer);
            }
        });
        graphsFolder.addEventListener('click', async () => {
            toggleNode(graphsFolder, graphsContainer);
            if (graphsContainer.children.length === 0) {
                await loadGraphs(db.name, graphsContainer);
            }
        });
        vectorsFolder.addEventListener('click', async () => {
            toggleNode(vectorsFolder, vectorsContainer);
            if (vectorsContainer.children.length === 0) {
                await loadVectors(db.name, vectorsContainer);
            }
        });
        procsFolder.addEventListener('click', async () => {
            toggleNode(procsFolder, procsContainer);
            if (procsContainer.children.length === 0) {
                await loadProcedures(db.name, procsContainer);
            }
        });
        funcsFolder.addEventListener('click', async () => {
            toggleNode(funcsFolder, funcsContainer);
            if (funcsContainer.children.length === 0) {
                await loadFunctions(db.name, funcsContainer);
            }
        });
    }

    renderSecurityTree(treeView);
    renderEndpointsTree(treeView);
}

// Create Tree Node
function createTreeNode(text, icon, expandable = false) {
    const node = document.createElement('div');
    node.className = 'tree-node';
    node.innerHTML = `
        <span class="tree-icon">${expandable ? '▶' : icon}</span>
        <span>${text}</span>
    `;
    return node;
}

// Toggle Node
function toggleNode(node, childrenContainer) {
    const icon = node.querySelector('.tree-icon');
    if (childrenContainer.style.display === 'none') {
        childrenContainer.style.display = 'block';
        icon.textContent = '▼';
        node.classList.add('expanded');
    } else {
        childrenContainer.style.display = 'none';
        icon.textContent = '▶';
        node.classList.remove('expanded');
    }
}

// Load Tables
async function loadTables(dbName, container) {
    try {
        const response = await apiFetch(`/api/databases/${dbName}/tables`);
        const tables = await response.json();

        container.innerHTML = '';
        tables.forEach(table => {
            const tableNode = createTreeNode(`${table.name} (${table.rows} rows)`, '📄');
            tableNode.addEventListener('click', () => {
                insertQuery(`SELECT * FROM ${table.name}`);
            });
            attachContextMenu(tableNode, [
                {
                    label: 'Properties',
                    action: () => openPropertiesModal(
                        `Table Properties: ${table.name}`,
                        [
                            { label: 'Name', value: table.name },
                            { label: 'Database', value: dbName },
                            { label: 'Columns', value: String(table.columns) },
                            { label: 'Rows', value: String(table.rows) },
                        ],
                    ),
                },
                {
                    label: 'Select Top 100',
                    action: async () => {
                        insertQuery(`SELECT * FROM ${table.name}`);
                        await previewTopRows(dbName, table.name, 100);
                    },
                },
                {
                    label: 'Edit Top 50',
                    action: () => openEditTopRows(dbName, table.name),
                },
            ]);
            container.appendChild(tableNode);
        });
    } catch (error) {
        console.error('Error loading tables:', error);
    }
}

// Load Graphs
async function loadGraphs(dbName, container) {
    try {
        const response = await apiFetch(`/api/databases/${dbName}/graphs`);
        const graphs = await response.json();

        container.innerHTML = '';
        graphs.forEach(graph => {
            const graphNode = createTreeNode(`${graph.name} (${graph.nodes} nodes, ${graph.edges} edges)`, '🔗');
            graphNode.addEventListener('click', () => {
                insertQuery(`SELECT * FROM GRAPH ${graph.name}`);
            });
            container.appendChild(graphNode);
        });
    } catch (error) {
        console.error('Error loading graphs:', error);
    }
}

// Load Vectors
async function loadVectors(dbName, container) {
    try {
        const response = await apiFetch(`/api/databases/${dbName}/vectors`);
        const vectors = await response.json();

        container.innerHTML = '';
        vectors.forEach(vector => {
            const vectorNode = createTreeNode(`${vector.name} (dim: ${vector.dimension}, count: ${vector.count})`, '🎯');
            vectorNode.addEventListener('click', () => {
                insertQuery(`SELECT * FROM VECTOR ${vector.name}`);
            });
            container.appendChild(vectorNode);
        });
    } catch (error) {
        console.error('Error loading vectors:', error);
    }
}

// Load Procedures
async function loadProcedures(dbName, container) {
    try {
        const response = await apiFetch(`/api/databases/${dbName}/procedures`);
        const procs = await response.json();

        container.innerHTML = '';
        procs.forEach(proc => {
            const procNode = createTreeNode(`${proc.name} (${proc.parameters} params)`, '⚙️');
            procNode.addEventListener('click', () => {
                insertQuery(`CALL ${proc.name}()`);
            });
            container.appendChild(procNode);
        });
    } catch (error) {
        console.error('Error loading procedures:', error);
    }
}

// Load Functions
async function loadFunctions(dbName, container) {
    try {
        const response = await apiFetch(`/api/databases/${dbName}/functions`);
        const funcs = await response.json();

        container.innerHTML = '';
        funcs.forEach(func => {
            const funcNode = createTreeNode(`${func.name} (${func.parameters} params) -> ${func.return_type}`, 'ƒ');
            funcNode.addEventListener('click', () => {
                // Not standard SQL, but a good UI placeholder
                insertQuery(`-- View function ${func.name}`);
            });
            container.appendChild(funcNode);
        });
    } catch (error) {
        console.error('Error loading functions:', error);
    }
}

// Execute Query
async function executeQuery() {
    const sql = document.getElementById('sql-editor').value.trim();
    if (!sql) {
        showError('Please enter a SQL query');
        return;
    }

    try {
        const response = await apiFetch(`/api/query`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
            },
            body: JSON.stringify({ sql, database: currentDatabase }),
        });

        const result = await response.json();

        if (result.success) {
            if (result.rows && result.columns) {
                renderResults(result.columns, result.rows);
                document.getElementById('results-info').textContent = `${result.rows.length} row(s) returned`;
            } else {
                showSuccess(result.message);
            }
        } else {
            showError(result.message);
        }
    } catch (error) {
        console.error('Error executing query:', error);
        showError(error.message || 'Failed to execute query');
    }
}

async function explainQuery() {
    const sql = document.getElementById('sql-editor').value.trim();
    if (!sql) {
        showError('Please enter a SQL query to explain');
        return;
    }

    try {
        const response = await apiFetch(`/api/explain`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
            },
            body: JSON.stringify({ sql, database: currentDatabase }),
        });
        const result = await response.json();
        if (!result.success) {
            showError(result.message || 'EXPLAIN failed');
            return;
        }
        renderExplainPlan(result);
        document.getElementById('results-info').textContent =
            `Query plan · estimated cost ${result.estimated_cost ?? '?'}`;
    } catch (error) {
        console.error('Error explaining query:', error);
        showError(error.message || 'Failed to explain query');
    }
}

function renderExplainPlan(plan) {
    const container = document.getElementById('results-content');
    const steps = plan.steps || [];
    const treeLines = (plan.tree || plan.summary || '')
        .split('\n')
        .filter(Boolean);

    const nodesHtml = steps.map((step, index) => {
        const isLast = index === steps.length - 1;
        const connector = index === 0 ? '' : (isLast ? '└── ' : '├── ');
        return `
            <div class="explain-node ${index === 0 ? 'explain-root' : ''}">
                <span class="explain-connector">${connector}</span>
                <span class="explain-op">${escapeHtml(step.op)}</span>
                <span class="explain-detail">${escapeHtml(step.detail || '')}</span>
            </div>
        `;
    }).join('');

    const treeHtml = treeLines.map(line =>
        `<div class="explain-tree-line">${escapeHtml(line)}</div>`
    ).join('');

    container.innerHTML = `
        <div class="explain-plan">
            <div class="explain-header">
                <h4>Query Plan</h4>
                <span class="explain-cost">cost: ${plan.estimated_cost ?? 'n/a'}</span>
            </div>
            <div class="explain-tree">${nodesHtml || treeHtml || '<div class="empty-state">No plan steps</div>'}</div>
        </div>
    `;
}

function escapeHtml(value) {
    return String(value)
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;');
}

// Save to Storage
async function saveToStorage() {
    try {
        const response = await apiFetch(`/api/loadToStorage`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
            },
            body: JSON.stringify({ database: currentDatabase }),
        });

        const result = await response.json();

        if (result.success) {
            showSuccess(result.message);
        } else {
            showError(result.message);
        }
    } catch (error) {
        console.error('Error saving to storage:', error);
        showError(error.message || 'Failed to save database to storage');
    }
}

async function dropManagedDatabase(databaseName) {
    const confirmed = window.confirm(`Drop database '${databaseName}'?`);
    if (!confirmed) {
        return;
    }

    try {
        const response = await apiFetch(`/api/databases/${encodeURIComponent(databaseName)}`, {
            method: 'DELETE',
        });
        const result = await response.json();
        if (!response.ok || result.success === false) {
            throw new Error(result.message || `Failed to drop database '${databaseName}'`);
        }

        if (currentDatabase === databaseName) {
            currentDatabase = 'master';
            updateCurrentDatabaseLabel();
        }

        await loadDatabases();
        await loadAdminOverview();
        showSuccess(result.message || `Database '${databaseName}' dropped`);
    } catch (error) {
        console.error('Drop database failed:', error);
        showError(error.message || `Failed to drop database '${databaseName}'`);
    }
}

async function previewTopRows(dbName, tableName, limit) {
    try {
        currentDatabase = dbName;
        updateCurrentDatabaseLabel();

        const response = await apiFetch(`/api/query`, {
            method: 'POST',
            headers: {
                'Content-Type': 'application/json',
            },
            body: JSON.stringify({ sql: `SELECT * FROM ${tableName}`, database: dbName }),
        });
        const result = await response.json();
        if (!result.success) {
            throw new Error(result.message || `Failed to read '${tableName}'`);
        }

        const allRows = result.rows || [];
        const visibleRows = allRows.slice(0, limit);
        renderResults(result.columns || [], visibleRows);
        document.getElementById('results-info').textContent = `Showing ${visibleRows.length} of ${allRows.length} row(s) from ${tableName}`;
    } catch (error) {
        console.error('Preview top rows failed:', error);
        showError(error.message || `Failed to preview '${tableName}'`);
    }
}

async function openEditTopRows(dbName, tableName) {
    currentDatabase = dbName;
    updateCurrentDatabaseLabel();
    insertQuery(`-- Edit Top 50 starter for ${tableName}
-- BrainDB web UI does not yet support direct grid editing.
-- Review the first 50 rows below, then use INSERT/DELETE or other supported commands.
SELECT * FROM ${tableName}`);
    await previewTopRows(dbName, tableName, 50);
    document.getElementById('results-info').textContent = `Showing first 50 row(s) from ${tableName}. Direct grid edit is not implemented yet.`;
}

// Render Results
function renderResults(columns, rows) {
    const resultsContent = document.getElementById('results-content');

    let html = '<table class="results-table"><thead><tr>';
    columns.forEach(col => {
        html += `<th>${col}</th>`;
    });
    html += '</tr></thead><tbody>';

    rows.forEach(row => {
        html += '<tr>';
        row.forEach(cell => {
            html += `<td>${cleanValue(cell)}</td>`;
        });
        html += '</tr>';
    });

    html += '</tbody></table>';
    resultsContent.innerHTML = html;
}

function escapeHtml(value) {
    return String(value)
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;')
        .replace(/'/g, '&#39;');
}

// Clean Value - Remove data type wrappers like Int(123) -> 123
// Special handling for Image type - display as actual image
function cleanValue(value) {
    // Check if it's an Image type with base64 data
    if (value.startsWith('Image(')) {
        const match = value.match(/^Image\("(.*)"\)$/);
        if (match) {
            const base64Data = match[1];
            // Return an img tag with the base64 data
            return `<img src="data:image/png;base64,${base64Data}" style="max-width: 200px; max-height: 200px; object-fit: contain;" alt="Image" />`;
        }
    }

    // Match patterns like Int(123), Varchar("text"), Float(3.14)
    const match = value.match(/^\w+\((.*)\)$/);
    if (match) {
        let cleaned = match[1];
        // Remove surrounding quotes if present
        if (cleaned.startsWith('"') && cleaned.endsWith('"')) {
            cleaned = cleaned.slice(1, -1);
        }
        return cleaned;
    }
    return value;
}

// Show Error
function showError(message) {
    const resultsContent = document.getElementById('results-content');
    resultsContent.innerHTML = `<div class="error-message">❌ ${message}</div>`;
    document.getElementById('results-info').textContent = '';
}

// Show Success
function showSuccess(message) {
    const resultsContent = document.getElementById('results-content');
    resultsContent.innerHTML = `<div class="success-message">✅ ${message}</div>`;
    document.getElementById('results-info').textContent = '';
}

// Clear Editor
function clearEditor() {
    document.getElementById('sql-editor').value = '';
    document.getElementById('sql-editor').focus();
}

// Insert Query
function insertQuery(query) {
    document.getElementById('sql-editor').value = query;
    document.getElementById('sql-editor').focus();
}

async function saveQueryToFile() {
    const sql = document.getElementById('sql-editor').value.trim();
    if (!sql) {
        showError('Please enter a query before saving');
        return;
    }

    const defaultName = buildDefaultBqlFileName();

    try {
        if (window.showSaveFilePicker) {
            const handle = await window.showSaveFilePicker({
                suggestedName: defaultName,
                types: [
                    {
                        description: 'Brain Query Language',
                        accept: {
                            'text/plain': ['.bql'],
                        },
                    },
                ],
            });
            const writable = await handle.createWritable();
            await writable.write(sql.endsWith('\n') ? sql : `${sql}\n`);
            await writable.close();
        } else {
            const blob = new Blob([sql.endsWith('\n') ? sql : `${sql}\n`], { type: 'text/plain;charset=utf-8' });
            const url = URL.createObjectURL(blob);
            const link = document.createElement('a');
            link.href = url;
            link.download = defaultName;
            document.body.appendChild(link);
            link.click();
            document.body.removeChild(link);
            URL.revokeObjectURL(url);
        }

        showSuccess(`Query saved as ${defaultName}`);
    } catch (error) {
        if (error && error.name === 'AbortError') {
            return;
        }
        console.error('Failed to save query:', error);
        showError('Failed to save .bql query file');
    }
}

function buildDefaultBqlFileName() {
    const now = new Date();
    const pad = value => String(value).padStart(2, '0');
    const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}_${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`;
    return `query_${stamp}.bql`;
}

function openTerminalPage() {
    window.open(`${API_BASE}/terminal.html`, '_blank', 'noopener');
}

function toggleHelpMenu(event) {
    event.stopPropagation();
    const button = document.getElementById('help-btn');
    const dropdown = document.getElementById('help-dropdown');
    const expanded = !dropdown.classList.contains('hidden');
    dropdown.classList.toggle('hidden', expanded);
    button.setAttribute('aria-expanded', String(!expanded));
}

function hideHelpMenu() {
    document.getElementById('help-dropdown').classList.add('hidden');
    document.getElementById('help-btn').setAttribute('aria-expanded', 'false');
}

function openBrainDbHelp() {
    hideHelpMenu();
    window.open(`${API_BASE}/help.html`, '_blank', 'noopener');
}

function openApiDocs() {
    hideHelpMenu();
    window.open(`${API_BASE}/api/docs/`, '_blank', 'noopener');
}
