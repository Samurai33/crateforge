//! Minimal blocking pool of read-only connections.

use std::{
    ops::Deref,
    sync::{Condvar, Mutex},
};

use rusqlite::Connection;

use crate::{DbError, Result};

#[derive(Debug)]
pub(crate) struct Pool {
    idle: Mutex<Vec<Connection>>,
    available: Condvar,
}

impl Pool {
    pub(crate) fn new(conns: Vec<Connection>) -> Self {
        Self {
            idle: Mutex::new(conns),
            available: Condvar::new(),
        }
    }

    /// Blocks until a connection is free.
    pub(crate) fn get(&self) -> Result<PooledConn<'_>> {
        let mut idle = self.idle.lock().map_err(|_| DbError::Poisoned)?;
        loop {
            if let Some(conn) = idle.pop() {
                return Ok(PooledConn {
                    pool: self,
                    conn: Some(conn),
                });
            }
            idle = self.available.wait(idle).map_err(|_| DbError::Poisoned)?;
        }
    }
}

pub(crate) struct PooledConn<'a> {
    pool: &'a Pool,
    conn: Option<Connection>,
}

impl Deref for PooledConn<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        // `conn` is only taken in `drop`.
        self.conn
            .as_ref()
            .unwrap_or_else(|| unreachable!("connection used after drop"))
    }
}

impl Drop for PooledConn<'_> {
    fn drop(&mut self) {
        if let (Some(conn), Ok(mut idle)) = (self.conn.take(), self.pool.idle.lock()) {
            idle.push(conn);
            self.pool.available.notify_one();
        }
    }
}
