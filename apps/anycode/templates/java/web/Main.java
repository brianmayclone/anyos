package app;

import java.io.IOException;
import java.net.InetSocketAddress;

import com.sun.net.httpserver.HttpServer;

public class Main {
    public static void main(String[] args) throws IOException {
        HttpServer server = Service.create(new InetSocketAddress("127.0.0.1", 8080));
        server.start();
        System.out.println("Open http://127.0.0.1:" + server.getAddress().getPort());
    }
}
