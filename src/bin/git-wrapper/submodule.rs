use git2::{FetchOptions, ProxyOptions, RemoteCallbacks, Repository, SubmoduleUpdateOptions};

const MAX_SUBMODULE_DEPTH: usize = 3;

pub fn clone_submodules(repo: &Repository, depth: usize) -> Result<(), git2::Error> {
    if depth >= MAX_SUBMODULE_DEPTH {
        eprintln!("Warning: maximum submodule recursion depth reached");
        eprintln!("Skipping nested submodules to avoid infinite recursion");
        return Ok(());
    }

    let submodules = repo.submodules()?;
    if submodules.is_empty() {
        return Ok(());
    }

    println!("Found {} submodule(s).", submodules.len());

    for mut submodule in submodules {
        let name = submodule.name()?;
        println!("Updating submodule '{}'...", name);

        submodule.init(false)?;

        let mut callbacks = RemoteCallbacks::new();
        crate::setup_callbacks(&mut callbacks);

        let mut fetch_opts = FetchOptions::new();
        fetch_opts.remote_callbacks(callbacks);

        let mut proxy_opts = ProxyOptions::new();
        crate::setup_proxy_options(&mut proxy_opts);
        fetch_opts.proxy_options(proxy_opts);

        let mut update_opts = SubmoduleUpdateOptions::new();
        update_opts.fetch(fetch_opts);

        submodule.update(true, Some(&mut update_opts))?;

        if let Ok(sub_repo) = submodule.open() {
            clone_submodules(&sub_repo, depth + 1)?;
        }
    }

    Ok(())
}

pub fn fetch_submodules(repo: &Repository) -> Result<(), git2::Error> {
    let submodules = repo.submodules()?;
    if submodules.is_empty() {
        return Ok(());
    }

    for submodule in submodules {
        let name = submodule.name()?;
        if let Ok(sub_repo) = submodule.open() {
            println!("Fetching submodule '{}'...", name);

            let mut callbacks = RemoteCallbacks::new();
            crate::setup_callbacks(&mut callbacks);

            let mut fetch_opts = FetchOptions::new();
            fetch_opts.remote_callbacks(callbacks);

            let mut proxy_opts = ProxyOptions::new();
            crate::setup_proxy_options(&mut proxy_opts);
            fetch_opts.proxy_options(proxy_opts);

            if let Ok(mut remote) = sub_repo.find_remote("origin") {
                remote.fetch(&[] as &[&str], Some(&mut fetch_opts), None)?;
            }
        }
    }

    Ok(())
}

pub fn checkout_submodules(repo: &Repository) -> Result<(), git2::Error> {
    let submodules = repo.submodules()?;
    if submodules.is_empty() {
        return Ok(());
    }

    for submodule in submodules {
        let name = submodule.name()?;
        if let Ok(sub_repo) = submodule.open() {
            if let Some(oid) = submodule.index_id() {
                let object = sub_repo.find_object(oid, None)?;
                let mut checkout_options = git2::build::CheckoutBuilder::default();

                sub_repo.checkout_tree(&object, Some(&mut checkout_options))?;
                sub_repo.set_head_detached(oid)?;

                println!("Updated submodule '{}' to {}.", name, oid);
            }
        }
    }

    Ok(())
}
