use super::*;

/// **A send hands the socket at most [`WRITE_PIECE`]**, where the socket has room for much
/// more: both ends' buffers are made large, so that one send of the whole string would take
/// several pieces' worth at once.
#[test]
fn a_send_takes_at_most_one_piece() {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a listener");
    let client = std::net::TcpStream::connect(listener.local_addr().expect("its address"))
        .expect("a connection");
    let (server, _) = listener.accept().expect("the accepted end");
    for end in [&client, &server] {
        rustix::net::sockopt::set_socket_send_buffer_size(end, 8 << 20).expect("a send buffer");
        rustix::net::sockopt::set_socket_recv_buffer_size(end, 8 << 20).expect("a receive buffer");
    }
    client.set_nonblocking(true).expect("a non-blocking client");
    let mut transport = Transport::Plain(Plain::new(OwnedFd::from(client)));
    let sent = transport
        .send(&vec![b'x'; 64 << 20])
        .expect("room for a piece");
    assert!(sent > 0 && sent <= WRITE_PIECE, "{sent}");
    drop(server);
}
