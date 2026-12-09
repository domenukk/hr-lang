use rustc_hash::FxHashMap;

#[derive(Clone, Debug)]
struct DependencyInfo {
    before: String,
    after: String,
    span: crate::span::Span,
}

/// Lock-order dependency graph for static deadlock cycle detection.
#[derive(Default, Debug)]
pub struct LockOrderGraph {
    dependencies: Vec<DependencyInfo>,
    errors: Vec<crate::error::HrError>,
}

impl LockOrderGraph {
    pub(crate) fn record_dependency(
        &mut self,
        before: String,
        after: String,
        span: crate::span::Span,
    ) {
        if before == after {
            return;
        }
        if self
            .dependencies
            .iter()
            .any(|d| d.before == before && d.after == after)
        {
            return;
        }
        self.dependencies.push(DependencyInfo {
            before: before.clone(),
            after: after.clone(),
            span,
        });

        if let Some(cycle) = self.has_cycle() {
            let mut msg = format!(
                "🚫 DramaAlert | TOXIC RELATIONSHIP CYCLE (DEADLOCK RISK): \
                 Toxic drama cycle detected! Relationship loop: {} 🔄\n",
                cycle.join(" -> ")
            );

            msg.push_str("   Details of the toxic loop:\n");
            for i in 0..cycle.len() - 1 {
                let u = &cycle[i];
                let v = &cycle[i + 1];
                if let Some(dep) = self
                    .dependencies
                    .iter()
                    .find(|d| &d.before == u && &d.after == v)
                {
                    msg.push_str(&format!(
                        "     - '{}' was held while chasing '{}' at line {}\n",
                        u, v, dep.span.line
                    ));
                }
            }

            self.errors.push(crate::error::HrError::new(
                crate::error::ErrorKind::Consent,
                msg,
                Some(span),
            ));
        }
    }

    pub fn get_errors(&self) -> Vec<crate::error::HrError> {
        self.errors.clone()
    }

    fn has_cycle(&self) -> Option<Vec<String>> {
        let mut adj: FxHashMap<String, Vec<String>> = FxHashMap::default();
        for dep in &self.dependencies {
            adj.entry(dep.before.clone())
                .or_default()
                .push(dep.after.clone());
        }

        let mut visited = FxHashMap::default(); // 0 = unvisited, 1 = visiting, 2 = visited

        for node in adj.keys() {
            let mut path = Vec::new();
            if let Some(cycle) = self.dfs(node, &adj, &mut visited, &mut path) {
                return Some(cycle);
            }
        }
        None
    }

    fn dfs(
        &self,
        node: &str,
        adj: &FxHashMap<String, Vec<String>>,
        visited: &mut FxHashMap<String, u8>,
        path: &mut Vec<String>,
    ) -> Option<Vec<String>> {
        visited.insert(node.to_string(), 1);
        path.push(node.to_string());

        if let Some(neighbors) = adj.get(node) {
            for neighbor in neighbors {
                const UNVISITED_STATE: u8 = 0;
                let state = match visited.get(neighbor).copied() {
                    Some(st) => st,
                    None => UNVISITED_STATE,
                };
                if state == 1 {
                    if let Some(pos) = path.iter().position(|x| x == neighbor) {
                        let mut cycle = path[pos..].to_vec();
                        cycle.push(neighbor.clone());
                        return Some(cycle);
                    }
                    return Some(vec![neighbor.clone(), node.to_string(), neighbor.clone()]);
                } else if state == 0 {
                    if let Some(cycle) = self.dfs(neighbor, adj, visited, path) {
                        return Some(cycle);
                    }
                }
            }
        }

        path.pop();
        visited.insert(node.to_string(), 2);
        None
    }
}

fn possessive_name(owner: &str, member: &str) -> String {
    if owner.ends_with('s') {
        alloc::format!("{owner}' {member}")
    } else {
        alloc::format!("{owner}'s {member}")
    }
}

/// Returns true iff `ty` represents a lock/mutex type eligible for lock-order deadlock tracking.
pub(crate) fn is_mutex_type(ty: &crate::ast::types::HrType) -> bool {
    match ty {
        crate::ast::types::HrType::Named(n) | crate::ast::types::HrType::Generic(n, _) => {
            matches!(n.as_str(), "Mutex" | "RwLock" | "SpinLock")
        }
        crate::ast::types::HrType::Ref(inner, _) | crate::ast::types::HrType::RefMut(inner, _) => {
            is_mutex_type(inner)
        }
        _ => false,
    }
}

impl super::env::ConsentEnv {
    fn get_qualified_name(&self, var_name: &str) -> String {
        if let Some(info) = self.lookup(var_name) {
            if let Some(ref prefix) = info.func_prefix {
                return possessive_name(prefix, var_name);
            }
            return var_name.to_string();
        }
        if let Some(ref func_name) = self.current_function {
            possessive_name(func_name, var_name)
        } else {
            var_name.to_string()
        }
    }

    /// Records a lock acquisition on `lock_var` (e.g. `sync's mutex_lock m //`) against all
    /// currently held mutex locks in `active_mutex_locks`, flagging AB-BA cycles.
    pub(crate) fn record_mutex_lock(&mut self, lock_var: &str, line: usize) {
        let new_qualified = self.get_qualified_name(lock_var);
        let span = crate::span::Span::new(line, 1, 0, 1);
        {
            let mut graph = self.lock_graph.borrow_mut();
            for held in &self.active_mutex_locks {
                if held != &new_qualified {
                    graph.record_dependency(held.clone(), new_qualified.clone(), span);
                }
            }
        }
        if !self.active_mutex_locks.contains(&new_qualified) {
            self.active_mutex_locks.push(new_qualified);
        }
    }

    /// Releases a previously acquired mutex lock (`sync's mutex_unlock m //`).
    pub(crate) fn record_mutex_unlock(&mut self, lock_var: &str) {
        let qualified = self.get_qualified_name(lock_var);
        self.active_mutex_locks.retain(|held| held != &qualified);
    }

    /// Records lock-order dependencies ONLY for `Mutex`-typed whole-variable flings
    /// (never for plain `&x` / `&jk x` borrows of non-mutex values like `d-_-b`).
    pub(super) fn record_mutex_fling_dependencies(&self, new_var: &str, line: usize) {
        let new_is_mutex = self
            .lookup(new_var)
            .is_some_and(|info| is_mutex_type(&self.resolve_type(&info.ty)));
        if !new_is_mutex {
            return;
        }
        let new_qualified = self.get_qualified_name(new_var);
        let mut active_qualified_vars = Vec::new();

        for (path, fling_list) in &self.flings {
            if path.is_whole_var() {
                let var_name = path.root_var();
                if var_name == new_var {
                    continue;
                }
                let is_mutex = self
                    .lookup(var_name)
                    .is_some_and(|info| is_mutex_type(&self.resolve_type(&info.ty)));
                if !is_mutex {
                    continue;
                }
                let has_active = fling_list.iter().any(|f| !Self::is_fling_expired(f, line));
                if has_active {
                    active_qualified_vars.push(self.get_qualified_name(var_name));
                }
            }
        }

        let mut graph = self.lock_graph.borrow_mut();
        let span = crate::span::Span::new(line, 1, 0, 1);
        for active_var in active_qualified_vars {
            graph.record_dependency(active_var, new_qualified.clone(), span);
        }
    }
}
