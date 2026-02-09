pub fn default_threads() -> usize {
    #[cfg(target_os = "macos")]
    {
        let threads = num_cpus::get_physical();
        return threads.max(1);
    }

    #[cfg(not(target_os = "macos"))]
    {
        num_cpus::get().max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_threads_is_non_zero() {
        assert!(default_threads() > 0);
    }
}
